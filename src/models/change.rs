use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub sequence: u64,
    pub kind: String,
    pub session_id: Option<String>,
    pub payload: Value,
}
