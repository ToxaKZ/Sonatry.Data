use super::SourceReference;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    pub id: String,
    pub session_id: String,
    pub scope_id: String,
    pub kind: String,
    pub version: u32,
    #[serde(default)]
    pub source_hash: String,
    #[serde(default)]
    pub sources: Vec<SourceReference>,
    #[serde(default)]
    pub provider: Value,
    #[serde(default)]
    pub created_at: String,
    pub content: Value,
    #[serde(default = "super::yes")]
    pub needs_review: bool,
    #[serde(default)]
    pub processor_id: String,
    #[serde(default)]
    pub processor_version: String,
    #[serde(default)]
    pub configuration_hash: String,
    #[serde(default = "super::one")]
    pub payload_schema_version: u32,
}
