use crate::{DataError, MAX_REVISION, MAX_SAFE_INTEGER, Result, models::*};
use std::collections::HashSet;

pub fn id(value: &str) -> Result<()> {
    let parsed = uuid::Uuid::parse_str(value)
        .map_err(|_| DataError::invalid("Expected a UUID identifier"))?;
    if parsed.to_string() != value {
        return Err(DataError::invalid(
            "UUID identifiers must use lowercase hyphenated form",
        ));
    }
    Ok(())
}

pub fn text(value: &str, name: &str, maximum: usize) -> Result<()> {
    if value.trim().is_empty() || value.len() > maximum || value.chars().any(char::is_control) {
        return Err(DataError::invalid(format!(
            "{name} must be non-empty and at most {maximum} bytes without control characters"
        )));
    }
    Ok(())
}

pub fn page(page: &PageQuery) -> Result<()> {
    if !(1..=500).contains(&page.limit) || page.offset > i64::MAX as u64 {
        return Err(DataError::invalid(
            "Page limit must be 1–500 and offset must fit a signed 64-bit value",
        ));
    }
    Ok(())
}

pub fn session(session: &Session) -> Result<()> {
    id(&session.id)?;
    text(&session.title, "Session title", 1024)?;
    if session.title.chars().count() > 256 {
        return Err(DataError::invalid(
            "Session title is limited to 256 characters",
        ));
    }
    text(&session.state, "Session state", 32)?;
    if session.revision > MAX_REVISION {
        return Err(DataError::invalid("Session revision exceeds 2147483647"));
    }
    json(&session.metadata)?;
    Ok(())
}

pub fn track(track: &Track) -> Result<()> {
    id(&track.session_id)?;
    text(&track.id, "Track ID", 128)?;
    if !(1..=8).contains(&track.channels) || !(1..=384_000).contains(&track.sample_rate) {
        return Err(DataError::invalid(
            "Track requires 1–8 channels and a sample rate of 1–384000 Hz",
        ));
    }
    json(&track.metadata)?;
    Ok(())
}

pub fn segment(segment: &Segment) -> Result<()> {
    id(&segment.segment_id)?;
    id(&segment.session_id)?;
    text(&segment.track_id, "Track ID", 128)?;
    if segment.start_us < 0
        || segment.end_us <= segment.start_us
        || segment.end_us > MAX_SAFE_INTEGER as i64
        || segment.revision == 0
        || segment.revision > MAX_REVISION
        || segment.text.len() > 1_048_576
    {
        return Err(DataError::invalid(
            "Segment requires a positive revision, an increasing non-negative microsecond range up to 9007199254740991 and text up to 1 MiB",
        ));
    }
    text(&segment.language, "Language", 32)?;
    Ok(())
}

pub fn sources(sources: &[SourceReference]) -> Result<()> {
    if sources.len() > 10000 {
        return Err(DataError::invalid(
            "At most 10000 source references are allowed",
        ));
    }
    let mut unique = HashSet::new();
    for source in sources {
        id(&source.segment_id)?;
        if source.revision == 0
            || source.revision > MAX_REVISION
            || !["primary", "context"].contains(&source.role.as_str())
            || !unique.insert(source)
        {
            return Err(DataError::invalid(
                "Sources require a positive revision, primary/context role and no duplicates",
            ));
        }
    }
    Ok(())
}

pub fn artifact(artifact: &Artifact) -> Result<()> {
    id(&artifact.id)?;
    id(&artifact.session_id)?;
    text(&artifact.scope_id, "Scope", 128)?;
    text(&artifact.kind, "Artifact kind", 128)?;
    if artifact.version == 0
        || artifact.version > MAX_REVISION
        || artifact.payload_schema_version == 0
        || artifact.payload_schema_version > MAX_REVISION
    {
        return Err(DataError::invalid(
            "Artifact version and payload schema version must be positive",
        ));
    }
    sources(&artifact.sources)?;
    json(&artifact.content)?;
    json(&artifact.provider)?;
    Ok(())
}

pub fn document(document: &Document) -> Result<()> {
    if let Some(session) = &document.session_id {
        id(session)?;
    }
    text(&document.id, "Document ID", 256)?;
    text(&document.kind, "Document kind", 128)?;
    text(&document.scope_id, "Scope", 128)?;
    if document.revision == 0 || document.revision > MAX_REVISION {
        return Err(DataError::invalid("Document revision must be positive"));
    }
    json(&document.payload)?;
    Ok(())
}

pub fn json(value: &serde_json::Value) -> Result<()> {
    if serde_json::to_vec(value)?.len() > 1_048_576 {
        return Err(DataError::invalid("JSON payload exceeds 1 MiB"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timestamps_accept_safe_boundary_and_reject_unrepresentable_values() {
        let mut value:Segment=serde_json::from_value(serde_json::json!({"segmentId":uuid::Uuid::new_v4(),"sessionId":uuid::Uuid::new_v4(),"trackId":"audio","startUs":9007199254740990_i64,"endUs":9007199254740991_i64,"text":"Boundary","language":"en","revision":1})).unwrap();
        segment(&value).unwrap();
        value.end_us += 1;
        assert_eq!(segment(&value).unwrap_err().code, "invalid_input");
    }

    #[test]
    fn revisions_versions_and_sources_use_the_shared_signed_integer_boundary() {
        let id = uuid::Uuid::new_v4().to_string();
        let mut value:Segment=serde_json::from_value(serde_json::json!({"segmentId":id,"sessionId":id,"trackId":"audio","startUs":0,"endUs":1,"text":"Boundary","language":"en","revision":2147483647})).unwrap();
        segment(&value).unwrap();
        value.revision += 1;
        assert!(segment(&value).is_err());
        let mut references = vec![SourceReference {
            segment_id: id.clone(),
            revision: 2_147_483_647,
            role: "primary".into(),
        }];
        sources(&references).unwrap();
        references[0].revision += 1;
        assert!(sources(&references).is_err());
        let mut value:Artifact=serde_json::from_value(serde_json::json!({"id":id,"sessionId":id,"scopeId":"test","kind":"analysis","version":2147483647,"payloadSchemaVersion":2147483647,"content":null,"provider":null})).unwrap();
        artifact(&value).unwrap();
        value.version += 1;
        assert!(artifact(&value).is_err());
        value.version = 1;
        value.payload_schema_version += 1;
        assert!(artifact(&value).is_err());
        let mut value:Document=serde_json::from_value(serde_json::json!({"id":"test","scopeId":"test","kind":"notes","revision":2147483647,"payload":null})).unwrap();
        document(&value).unwrap();
        value.revision += 1;
        assert!(document(&value).is_err());
    }
}
