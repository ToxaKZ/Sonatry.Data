use std::{collections::HashMap, path::Path};

use async_trait::async_trait;
use sonatry_data::{
    AudioStore, DataError, Result,
    models::{AudioInfo, AudioReceipt, Track},
};
use tokio::sync::Mutex;

type TrackKey = (String, String);
type AudioTracks = HashMap<TrackKey, Vec<u8>>;

// Test-only storage provider: PCM lives in memory, with no filesystem or SQL backend.
pub struct MemoryAudioStore {
    tracks: HashMap<TrackKey, Track>,
    bytes: Mutex<AudioTracks>,
}

impl MemoryAudioStore {
    pub fn new(tracks: Vec<Track>) -> Self {
        Self {
            tracks: tracks
                .into_iter()
                .map(|track| ((track.session_id.clone(), track.id.clone()), track))
                .collect(),
            bytes: Mutex::new(HashMap::new()),
        }
    }

    fn track(&self, session_id: &str, track_id: &str) -> Result<&Track> {
        self.tracks
            .get(&(session_id.into(), track_id.into()))
            .ok_or_else(|| DataError::missing("Track"))
    }

    fn info(track: &Track, byte_length: usize) -> AudioInfo {
        AudioInfo {
            session_id: track.session_id.clone(),
            track_id: track.id.clone(),
            sample_rate: track.sample_rate,
            channels: track.channels,
            frame_count: byte_length as u64 / (u64::from(track.channels) * 2),
            byte_length: byte_length as u64,
            format: "pcm_s16le".into(),
        }
    }
}

#[async_trait]
impl AudioStore for MemoryAudioStore {
    async fn append_audio(
        &self,
        session_id: &str,
        track_id: &str,
        expected_frames: Option<u64>,
        pcm: &[u8],
    ) -> Result<AudioInfo> {
        let track = self.track(session_id, track_id)?;
        let frame_bytes = usize::from(track.channels) * 2;
        if pcm.is_empty() || pcm.len() > 8_388_608 || !pcm.len().is_multiple_of(frame_bytes) {
            return Err(DataError::invalid(
                "Append requires complete PCM16 frames within 8 MiB",
            ));
        }
        let mut tracks = self.bytes.lock().await;
        let bytes = tracks
            .entry((session_id.into(), track_id.into()))
            .or_default();
        let current = (bytes.len() / frame_bytes) as u64;
        if let Some(expected) = expected_frames
            && expected != current
        {
            if expected < current {
                let start = expected as usize * frame_bytes;
                if let Some(end) = start.checked_add(pcm.len())
                    && bytes.get(start..end) == Some(pcm)
                {
                    return Ok(Self::info(track, bytes.len()));
                }
            }
            return Err(DataError::conflict());
        }
        bytes.extend_from_slice(pcm);
        Ok(Self::info(track, bytes.len()))
    }

    async fn import_audio(
        &self,
        session_id: &str,
        track_id: &str,
        wav: &Path,
    ) -> Result<AudioInfo> {
        let mut reader = hound::WavReader::open(wav)
            .map_err(|_| DataError::new("invalid_audio", "Cannot read test WAV"))?;
        let spec = reader.spec();
        let track = self.track(session_id, track_id)?;
        if spec.sample_format != hound::SampleFormat::Int || spec.bits_per_sample != 16 {
            return Err(DataError::new("invalid_audio", "Import requires PCM16"));
        }
        if spec.channels != track.channels || spec.sample_rate != track.sample_rate {
            return Err(DataError::new(
                "audio_format_conflict",
                "Test track format differs from the WAV",
            ));
        }
        let mut bytes = Vec::new();
        for sample in reader.samples::<i16>() {
            if bytes.len() >= 8_388_608 {
                return Err(DataError::invalid("Test WAV import is limited to 8 MiB"));
            }
            bytes.extend_from_slice(
                &sample
                    .map_err(|_| DataError::new("invalid_audio", "Truncated WAV"))?
                    .to_le_bytes(),
            );
        }
        let info = self
            .append_audio(session_id, track_id, Some(0), &bytes)
            .await?;
        if info.byte_length != bytes.len() as u64 {
            return Err(DataError::new(
                "audio_content_conflict",
                "Stored audio is longer than the WAV",
            ));
        }
        Ok(info)
    }

    async fn audio_info(&self, session_id: &str, track_id: &str) -> Result<AudioInfo> {
        let track = self.track(session_id, track_id)?;
        let tracks = self.bytes.lock().await;
        Ok(Self::info(
            track,
            tracks
                .get(&(session_id.into(), track_id.into()))
                .map_or(0, Vec::len),
        ))
    }

    async fn audio_list(&self, session_id: &str) -> Result<Vec<AudioInfo>> {
        let tracks = self.bytes.lock().await;
        let mut infos: Vec<_> = self
            .tracks
            .values()
            .filter(|track| track.session_id == session_id)
            .map(|track| {
                Self::info(
                    track,
                    tracks
                        .get(&(track.session_id.clone(), track.id.clone()))
                        .map_or(0, Vec::len),
                )
            })
            .collect();
        infos.sort_by(|a, b| a.track_id.cmp(&b.track_id));
        Ok(infos)
    }

    async fn read_audio(
        &self,
        session_id: &str,
        track_id: &str,
        start_frame: u64,
        frame_count: u64,
    ) -> Result<(AudioReceipt, Vec<u8>)> {
        let track = self.track(session_id, track_id)?;
        let tracks = self.bytes.lock().await;
        let bytes = tracks
            .get(&(session_id.into(), track_id.into()))
            .map_or(&[][..], Vec::as_slice);
        let frame_bytes = u64::from(track.channels) * 2;
        let end = start_frame
            .checked_add(frame_count)
            .filter(|end| *end <= bytes.len() as u64 / frame_bytes)
            .ok_or_else(|| {
                DataError::new(
                    "range_unavailable",
                    "Requested audio has not been committed",
                )
            })?;
        let length = frame_count
            .checked_mul(frame_bytes)
            .filter(|length| *length <= 8_388_608)
            .ok_or_else(|| DataError::invalid("Audio reads are limited to 8 MiB"))?
            as usize;
        let output =
            bytes[(start_frame * frame_bytes) as usize..(end * frame_bytes) as usize].to_vec();
        Ok((
            AudioReceipt {
                sample_rate: track.sample_rate,
                channels: track.channels,
                start_frame,
                frame_count,
                byte_length: length,
            },
            output,
        ))
    }
}
