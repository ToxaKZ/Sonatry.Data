mod artifact;
mod artifact_query;
mod artifact_write;
mod audio_info;
mod audio_receipt;
mod change;
mod document;
mod document_query;
mod document_write;
mod page;
mod page_query;
mod search_hit;
mod search_query;
mod segment;
mod segment_query;
mod segment_write;
mod session;
mod source_reference;
mod track;
mod write_batch;

pub use artifact::Artifact;
pub use artifact_query::ArtifactQuery;
pub use artifact_write::ArtifactWrite;
pub use audio_info::AudioInfo;
pub use audio_receipt::AudioReceipt;
pub use change::Change;
pub use document::Document;
pub use document_query::DocumentQuery;
pub use document_write::DocumentWrite;
pub use page::Page;
pub use page_query::PageQuery;
pub use search_hit::SearchHit;
pub use search_query::SearchQuery;
pub use segment::Segment;
pub use segment_query::SegmentQuery;
pub use segment_write::SegmentWrite;
pub use session::Session;
pub use source_reference::SourceReference;
pub use track::Track;
pub use write_batch::WriteBatch;

pub(crate) fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub(crate) fn timestamp(value: &str) -> crate::Result<String> {
    use chrono::Datelike;
    let time = chrono::DateTime::parse_from_rfc3339(value)
        .map_err(|_| crate::DataError::invalid("Timestamps must use RFC3339 format"))?;
    let time = time.with_timezone(&chrono::Utc);
    if !(1..=9999).contains(&time.year()) {
        return Err(crate::DataError::invalid(
            "UTC timestamps must use years 0001–9999 for all language bindings",
        ));
    }
    Ok(time.to_rfc3339_opts(chrono::SecondsFormat::Nanos, true))
}

fn created_state() -> String {
    "created".into()
}
fn primary_role() -> String {
    "primary".into()
}
fn yes() -> bool {
    true
}
fn one() -> u32 {
    1
}
fn default_limit() -> u64 {
    100
}

#[cfg(test)]
mod tests {
    #[test]
    fn utc_timestamps_fit_dotnet_calendar_boundaries() {
        assert!(super::timestamp("0001-01-01T00:00:00Z").is_ok());
        assert!(super::timestamp("9999-12-31T23:59:59Z").is_ok());
        assert!(super::timestamp("0000-12-31T23:59:59Z").is_err());
        assert!(super::timestamp("0001-01-01T00:00:00+14:00").is_err());
    }
}
