use super::registry;
use crate::{
    AudioStore, DataError, DataRepository, Result, SearchIndex, SqliteRepository, models::*,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::Path;

fn field<T: DeserializeOwned>(request: &Value, name: &str) -> Result<T> {
    serde_json::from_value(
        request
            .get(name)
            .cloned()
            .ok_or_else(|| DataError::invalid(format!("The {name} field is required")))?,
    )
    .map_err(Into::into)
}

fn optional<T: DeserializeOwned>(request: &Value, name: &str) -> Result<Option<T>> {
    request
        .get(name)
        .filter(|value| !value.is_null())
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(Into::into)
}

fn typed<T: DeserializeOwned>(request: &Value) -> Result<T> {
    serde_json::from_value(request.clone()).map_err(Into::into)
}

fn info(repository: &SqliteRepository) -> Value {
    json!({"schemaVersion":1,"version":env!("CARGO_PKG_VERSION"),"capabilities":["sessions","segment-revisions","artifacts","documents","atomic-batch","migration-import","fts5","pcm-chunks","changes"],"recovery":repository.recovery})
}

pub async fn call(request: Value) -> Result<Value> {
    let op: String = field(&request, "op")?;
    if op == "store.open" {
        let path: String = field(&request, "path")?;
        let audio: Option<String> = optional(&request, "audioDirectory")?;
        if path.len() > 4096 || audio.as_ref().is_some_and(|path| path.len() > 4096) {
            return Err(DataError::invalid("A filesystem path exceeds 4096 bytes"));
        }
        let repository =
            SqliteRepository::open(Path::new(&path), audio.as_deref().map(Path::new)).await?;
        let mut data = info(&repository);
        data["storeId"] = json!(registry::insert(repository)?);
        return Ok(data);
    }
    let id = field(&request, "storeId")?;
    if op == "store.close" {
        registry::close(id).await?;
        return Ok(Value::Null);
    }
    let store = registry::get(id)?;
    let _read = store.gate.read().await;
    store.ensure_open()?;
    let repository = &store.repository;
    let session_id = || field::<String>(&request, "sessionId");
    let scope_id = || field::<String>(&request, "scopeId");
    let kind = || field::<String>(&request, "kind");
    match op.as_str() {
        "store.info" => Ok(info(repository)),
        "session.put" => Ok(serde_json::to_value(
            repository
                .put_session(
                    field(&request, "session")?,
                    optional(&request, "expectedRevision")?,
                )
                .await?,
        )?),
        "session.get" => Ok(serde_json::to_value(
            repository.session(&session_id()?).await?,
        )?),
        "session.list" => Ok(serde_json::to_value(
            repository.sessions(typed(&request)?).await?,
        )?),
        "session.delete" => {
            repository.delete_session(&session_id()?).await?;
            Ok(Value::Null)
        }
        "track.put" => Ok(serde_json::to_value(
            repository.put_track(field(&request, "track")?).await?,
        )?),
        "track.list" => Ok(serde_json::to_value(
            repository.tracks(&session_id()?).await?,
        )?),
        "batch.commit" => {
            repository.commit(typed(&request)?).await?;
            Ok(Value::Null)
        }
        "import.commit" => {
            repository.import(typed(&request)?).await?;
            Ok(Value::Null)
        }
        "segment.get" => Ok(serde_json::to_value(
            repository
                .segment(
                    &session_id()?,
                    &field::<String>(&request, "segmentId")?,
                    optional(&request, "revision")?,
                )
                .await?,
        )?),
        "segment.list" => Ok(serde_json::to_value(
            repository.segments(typed(&request)?).await?,
        )?),
        "artifact.latest" => Ok(serde_json::to_value(
            repository
                .latest_artifact(&session_id()?, &scope_id()?, &kind()?)
                .await?,
        )?),
        "artifact.list" => Ok(serde_json::to_value(
            repository.artifacts(typed(&request)?).await?,
        )?),
        "artifact.delete-session" => {
            repository.clear_artifacts(&session_id()?).await?;
            Ok(Value::Null)
        }
        "document.get" => Ok(serde_json::to_value(
            repository
                .document(&scope_id()?, &kind()?, &field::<String>(&request, "id")?)
                .await?,
        )?),
        "document.list" => Ok(serde_json::to_value(
            repository.documents(typed(&request)?).await?,
        )?),
        "document.delete-session" => {
            repository
                .clear_documents(
                    &session_id()?,
                    &scope_id()?,
                    optional::<String>(&request, "kind")?.as_deref(),
                )
                .await?;
            Ok(Value::Null)
        }
        "changes.list" => Ok(serde_json::to_value(
            repository
                .changes(
                    optional(&request, "after")?.unwrap_or(0),
                    optional(&request, "limit")?.unwrap_or(100),
                )
                .await?,
        )?),
        "search.query" => Ok(serde_json::to_value(
            repository.search(typed(&request)?).await?,
        )?),
        "audio.import" => Ok(serde_json::to_value(
            repository
                .import_audio(
                    &session_id()?,
                    &field::<String>(&request, "trackId")?,
                    Path::new(&field::<String>(&request, "path")?),
                )
                .await?,
        )?),
        "audio.info" => Ok(serde_json::to_value(
            repository
                .audio_info(&session_id()?, &field::<String>(&request, "trackId")?)
                .await?,
        )?),
        "audio.list" => Ok(serde_json::to_value(
            repository.audio_list(&session_id()?).await?,
        )?),
        _ => Err(DataError::new(
            "unknown_operation",
            "This operation is not supported by the installed Data ABI",
        )),
    }
}

pub async fn append(request: Value, pcm: &[u8]) -> Result<Value> {
    let store = registry::get(field(&request, "storeId")?)?;
    let _read = store.gate.read().await;
    store.ensure_open()?;
    Ok(serde_json::to_value(
        store
            .repository
            .append_audio(
                &field::<String>(&request, "sessionId")?,
                &field::<String>(&request, "trackId")?,
                optional(&request, "expectedFrames")?,
                pcm,
            )
            .await?,
    )?)
}

pub async fn read(request: Value) -> Result<(AudioReceipt, Vec<u8>)> {
    let store = registry::get(field(&request, "storeId")?)?;
    let _read = store.gate.read().await;
    store.ensure_open()?;
    store
        .repository
        .read_audio(
            &field::<String>(&request, "sessionId")?,
            &field::<String>(&request, "trackId")?,
            field(&request, "startFrame")?,
            field(&request, "frameCount")?,
        )
        .await
}
