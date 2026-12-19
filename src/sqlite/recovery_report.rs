use serde::Serialize;

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryReport {
    pub removed_orphan_files: usize,
    pub unavailable_chunks: usize,
}
