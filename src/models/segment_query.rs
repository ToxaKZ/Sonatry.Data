use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentQuery {
    pub session_id: String,
    #[serde(default)]
    pub track_id: Option<String>,
    #[serde(default)]
    pub start_us: Option<i64>,
    #[serde(default)]
    pub end_us: Option<i64>,
    #[serde(flatten)]
    pub page: super::PageQuery,
}
