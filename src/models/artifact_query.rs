use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactQuery {
    #[serde(default)]
    pub session_id: Option<String>,
    pub scope_id: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub sources: Vec<super::SourceReference>,
    #[serde(flatten)]
    pub page: super::PageQuery,
}
