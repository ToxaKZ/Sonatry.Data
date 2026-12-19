use crate::{
    Result,
    models::{AudioInfo, AudioReceipt},
};
use async_trait::async_trait;
use std::path::Path;

#[async_trait]
pub trait AudioStore: Send + Sync {
    async fn append_audio(
        &self,
        session_id: &str,
        track_id: &str,
        expected_frames: Option<u64>,
        pcm: &[u8],
    ) -> Result<AudioInfo>;
    async fn import_audio(&self, session_id: &str, track_id: &str, wav: &Path)
    -> Result<AudioInfo>;
    async fn audio_info(&self, session_id: &str, track_id: &str) -> Result<AudioInfo>;
    async fn audio_list(&self, session_id: &str) -> Result<Vec<AudioInfo>>;
    async fn read_audio(
        &self,
        session_id: &str,
        track_id: &str,
        start_frame: u64,
        frame_count: u64,
    ) -> Result<(AudioReceipt, Vec<u8>)>;
}
