use super::Artifact;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactWrite {
    pub artifact: Artifact,
    pub expected_version: Option<u32>,
}
