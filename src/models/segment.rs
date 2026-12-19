use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    pub segment_id: String,
    pub session_id: String,
    pub track_id: String,
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
    pub language: String,
    #[serde(default)]
    pub speaker_id: Option<String>,
    pub revision: u32,
    #[serde(default = "super::yes")]
    pub is_final: bool,
}
