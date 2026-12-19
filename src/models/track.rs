use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub session_id: String,
    pub id: String,
    #[serde(default)]
    pub label: String,
    pub sample_rate: u32,
    pub channels: u16,
    #[serde(default)]
    pub metadata: Value,
}
