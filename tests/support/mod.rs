#![allow(dead_code)]
use sonatry_data::{DataRepository, SqliteRepository, models::*};

pub fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub async fn session(store: &SqliteRepository) -> String {
    let id = id();
    store
        .put_session(
            Session {
                id: id.clone(),
                title: "Проверка хранения".into(),
                state: "completed".into(),
                created_at: String::new(),
                finished_at: None,
                metadata: serde_json::json!({"source":"synthetic"}),
                revision: 0,
            },
            Some(0),
        )
        .await
        .unwrap();
    store
        .put_track(Track {
            session_id: id.clone(),
            id: "audio".into(),
            label: "Synthetic audio".into(),
            sample_rate: 16000,
            channels: 1,
            metadata: serde_json::Value::Null,
        })
        .await
        .unwrap();
    id
}

pub fn segment(session_id: &str, text: &str) -> Segment {
    Segment {
        segment_id: id(),
        session_id: session_id.into(),
        track_id: "audio".into(),
        start_us: 0,
        end_us: 1_000_000,
        text: text.into(),
        language: "ru".into(),
        speaker_id: None,
        revision: 1,
        is_final: true,
    }
}

pub fn artifact(
    session_id: &str,
    scope: &str,
    sources: Vec<SourceReference>,
    version: u32,
) -> Artifact {
    Artifact {
        id: id(),
        session_id: session_id.into(),
        scope_id: scope.into(),
        kind: "translation".into(),
        version,
        source_hash: "test".into(),
        sources,
        provider: serde_json::json!({"id":"local-test","isLocal":true}),
        created_at: String::new(),
        content: serde_json::json!({"text":"Hello"}),
        needs_review: true,
        processor_id: "translator".into(),
        processor_version: "1".into(),
        configuration_hash: "settings-a".into(),
        payload_schema_version: 1,
    }
}

pub fn document(session_id: &str, scope: &str, id: &str, revision: u32) -> Document {
    Document {
        id: id.into(),
        kind: "obligation".into(),
        session_id: Some(session_id.into()),
        scope_id: scope.into(),
        revision,
        payload: serde_json::json!({"status":"proposed","text":"Проверить результат"}),
    }
}

pub fn source(segment: &Segment, role: &str) -> SourceReference {
    SourceReference {
        segment_id: segment.segment_id.clone(),
        revision: segment.revision,
        role: role.into(),
    }
}

pub fn artifacts(scope: &str, sources: Vec<SourceReference>) -> ArtifactQuery {
    ArtifactQuery {
        session_id: None,
        scope_id: scope.into(),
        kind: None,
        sources,
        page: PageQuery::default(),
    }
}

pub fn search(text: &str) -> SearchQuery {
    SearchQuery {
        query: text.into(),
        session_id: None,
        page: PageQuery::default(),
    }
}
