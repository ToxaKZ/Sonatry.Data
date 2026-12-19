use super::{ArtifactWrite, DocumentWrite, SegmentWrite};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteBatch {
    #[serde(default)]
    pub segments: Vec<SegmentWrite>,
    #[serde(default)]
    pub artifacts: Vec<ArtifactWrite>,
    #[serde(default)]
    pub documents: Vec<DocumentWrite>,
}
