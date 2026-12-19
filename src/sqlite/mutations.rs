use super::{SqliteRepository, decode};
use crate::{
    DataError, Result,
    entities::{self, session, track},
    models::*,
    validation,
};
use sea_orm::{
    ActiveModelTrait,
    ActiveValue::{NotSet, Set},
    ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, TransactionTrait,
};

impl SqliteRepository {
    pub(crate) async fn record_change<C: ConnectionTrait>(
        connection: &C,
        kind: &str,
        session_id: Option<&str>,
        payload: serde_json::Value,
    ) -> Result<()> {
        entities::change::ActiveModel {
            sequence: NotSet,
            kind: Set(kind.to_owned()),
            session_id: Set(session_id.map(str::to_owned)),
            payload: Set(serde_json::to_string(&payload)?),
        }
        .insert(connection)
        .await?;
        Ok(())
    }

    pub(crate) async fn save_session(
        &self,
        mut value: Session,
        expected: Option<u32>,
    ) -> Result<Session> {
        if expected.is_some_and(|revision| revision > crate::MAX_REVISION) {
            return Err(DataError::invalid("Expected revision exceeds 2147483647"));
        }
        let _writer = self.writer.lock().await;
        let transaction = self.db.begin().await?;
        let current = session::Entity::find_by_id(value.id.clone())
            .one(&transaction)
            .await?;
        let previous: Option<Session> = current
            .as_ref()
            .map(|row| decode(&row.payload))
            .transpose()?;
        if value.created_at.is_empty() {
            value.created_at = previous
                .as_ref()
                .map(|p| p.created_at.clone())
                .unwrap_or_else(crate::models::now);
        }
        value.created_at = crate::models::timestamp(&value.created_at)?;
        value.finished_at = value
            .finished_at
            .as_deref()
            .map(crate::models::timestamp)
            .transpose()?;
        validation::session(&value)?;
        if let Some(previous) = &previous {
            value.revision = previous.revision;
            if &value == previous {
                return Ok(previous.clone());
            }
        }
        let revision = previous.as_ref().map_or(0, |session| session.revision);
        if expected.is_some_and(|expected| expected != revision) {
            return Err(DataError::conflict());
        }
        value.revision = revision
            .checked_add(1)
            .filter(|revision| *revision <= crate::MAX_REVISION)
            .ok_or_else(|| DataError::invalid("Session revision overflow"))?;
        let model = session::ActiveModel {
            id: Set(value.id.clone()),
            title: Set(value.title.clone()),
            created_at: Set(value.created_at.clone()),
            revision: Set(value.revision as i64),
            payload: Set(serde_json::to_string(&value)?),
        };
        if current.is_some() {
            model.update(&transaction).await?;
        } else {
            model.insert(&transaction).await?;
        }
        Self::record_change(
            &transaction,
            "session.saved",
            Some(&value.id),
            serde_json::json!({"sessionId":value.id,"revision":value.revision}),
        )
        .await?;
        transaction.commit().await?;
        Ok(value)
    }

    pub(crate) async fn save_track(&self, value: Track) -> Result<Track> {
        validation::track(&value)?;
        let _writer = self.writer.lock().await;
        let transaction = self.db.begin().await?;
        Self::save_track_in(&transaction, &value).await?;
        transaction.commit().await?;
        Ok(value)
    }

    pub(crate) async fn save_track_in<C: ConnectionTrait>(
        connection: &C,
        value: &Track,
    ) -> Result<()> {
        if session::Entity::find_by_id(value.session_id.clone())
            .one(connection)
            .await?
            .is_none()
        {
            return Err(DataError::missing("Session"));
        }
        let previous = track::Entity::find_by_id((value.session_id.clone(), value.id.clone()))
            .one(connection)
            .await?;
        if let Some(previous) = &previous {
            let stored: Track = decode(&previous.payload)?;
            if &stored == value {
                return Ok(());
            }
            if (stored.channels != value.channels || stored.sample_rate != value.sample_rate)
                && entities::audio_chunk::Entity::find()
                    .filter(entities::audio_chunk::Column::SessionId.eq(&value.session_id))
                    .filter(entities::audio_chunk::Column::TrackId.eq(&value.id))
                    .one(connection)
                    .await?
                    .is_some()
            {
                return Err(DataError::new(
                    "audio_format_conflict",
                    "The format of a track with committed audio cannot change",
                ));
            }
        }
        let model = track::ActiveModel {
            session_id: Set(value.session_id.clone()),
            id: Set(value.id.clone()),
            payload: Set(serde_json::to_string(value)?),
        };
        if previous.is_some() {
            model.update(connection).await?;
        } else {
            model.insert(connection).await?;
        }
        Self::record_change(
            connection,
            "track.saved",
            Some(&value.session_id),
            serde_json::json!({"trackId":value.id}),
        )
        .await?;
        Ok(())
    }

    pub(crate) async fn remove_session(&self, id: &str) -> Result<()> {
        validation::id(id)?;
        let _writer = self.writer.lock().await;
        let transaction = self.db.begin().await?;
        let chunks = entities::audio_chunk::Entity::find()
            .filter(entities::audio_chunk::Column::SessionId.eq(id))
            .all(&transaction)
            .await?;
        transaction
            .execute_raw(sea_orm::Statement::from_sql_and_values(
                sea_orm::DbBackend::Sqlite,
                "DELETE FROM segment_search WHERE session_id = ?",
                [id.into()],
            ))
            .await?;
        let result = session::Entity::delete_by_id(id.to_owned())
            .exec(&transaction)
            .await?;
        if result.rows_affected == 0 {
            return Ok(());
        }
        Self::record_change(
            &transaction,
            "session.deleted",
            Some(id),
            serde_json::json!({"sessionId":id}),
        )
        .await?;
        transaction.commit().await?;
        self.corrupt_audio_tracks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id);
        for chunk in chunks {
            match std::fs::remove_file(self.chunk_path(&chunk.relative_path)?) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => {
                    return Err(DataError::new(
                        "audio_cleanup_failed",
                        "Session data was deleted, but audio cleanup needs to be retried on reopen",
                    ));
                }
            }
        }
        Ok(())
    }

    pub(crate) async fn remove_artifacts(&self, session_id: &str) -> Result<()> {
        validation::id(session_id)?;
        let _writer = self.writer.lock().await;
        let transaction = self.db.begin().await?;
        entities::artifact::Entity::delete_many()
            .filter(entities::artifact::Column::SessionId.eq(session_id))
            .exec(&transaction)
            .await?;
        Self::record_change(
            &transaction,
            "artifacts.cleared",
            Some(session_id),
            serde_json::json!({"sessionId":session_id}),
        )
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    pub(crate) async fn remove_documents(
        &self,
        session_id: &str,
        scope_id: &str,
        kind: Option<&str>,
    ) -> Result<()> {
        validation::id(session_id)?;
        validation::text(scope_id, "Scope", 128)?;
        if let Some(kind) = kind {
            validation::text(kind, "Document kind", 128)?;
        }
        let _writer = self.writer.lock().await;
        let transaction = self.db.begin().await?;
        let mut query = entities::document::Entity::delete_many()
            .filter(entities::document::Column::SessionId.eq(session_id))
            .filter(entities::document::Column::ScopeId.eq(scope_id));
        if let Some(kind) = kind {
            query = query.filter(entities::document::Column::Kind.eq(kind));
        }
        query.exec(&transaction).await?;
        Self::record_change(
            &transaction,
            "documents.cleared",
            Some(session_id),
            serde_json::json!({"scopeId":scope_id,"kind":kind}),
        )
        .await?;
        transaction.commit().await?;
        Ok(())
    }
}
