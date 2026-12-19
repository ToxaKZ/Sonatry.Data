use super::Segment;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentWrite {
    pub segment: Segment,
    pub expected_revision: u32,
}
