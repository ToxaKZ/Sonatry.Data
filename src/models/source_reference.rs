use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceReference {
    pub segment_id: String,
    pub revision: u32,
    #[serde(default = "super::primary_role")]
    pub role: String,
}
