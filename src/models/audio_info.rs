use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInfo {
    pub session_id: String,
    pub track_id: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub frame_count: u64,
    pub byte_length: u64,
    pub format: String,
}
