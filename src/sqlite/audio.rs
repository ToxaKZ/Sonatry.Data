use super::SqliteRepository;
use crate::{
    AudioStore, DataError, Result,
    entities::audio_chunk,
    models::{AudioInfo, AudioReceipt, Track},
    validation,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, ConnectionTrait, DbBackend, EntityTrait,
    ExprTrait, QueryFilter, QueryOrder, Statement, TransactionTrait,
};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

const MAX_AUDIO_BYTES: usize = 8 * 1024 * 1024;

impl SqliteRepository {
    async fn audio_info_for(&self, track: &Track) -> Result<AudioInfo> {
        // Recovery checks the existing index; appends can only extend its committed end.
        if self
            .corrupt_audio_tracks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&track.session_id)
            .is_some_and(|tracks| tracks.contains(&track.id))
        {
            return Err(DataError::new(
                "audio_corrupt",
                "Audio index contains a gap or overlapping chunks",
            ));
        }
        let row = self
            .db
            .query_one_raw(Statement::from_sql_and_values(
                DbBackend::Sqlite,
                "SELECT start_frame, frame_count FROM audio_chunks
                WHERE session_id=? AND track_id=? ORDER BY start_frame DESC LIMIT 1",
                [track.session_id.clone().into(), track.id.clone().into()],
            ))
            .await?;
        let frames = if let Some(row) = row {
            let start: i64 = row.try_get("", "start_frame")?;
            let count: i64 = row.try_get("", "frame_count")?;
            start
                .checked_add(count)
                .filter(|_| start >= 0 && count > 0)
                .ok_or_else(|| DataError::new("audio_corrupt", "Invalid audio index position"))?
                as u64
        } else {
            0
        };
        let byte_length = audio_length(frames, track.channels)?;
        Ok(AudioInfo {
            session_id: track.session_id.clone(),
            track_id: track.id.clone(),
            sample_rate: track.sample_rate,
            channels: track.channels,
            frame_count: frames,
            byte_length,
            format: "pcm_s16le".into(),
        })
    }

    async fn append_audio_inner(
        &self,
        session_id: &str,
        track_id: &str,
        expected_frames: Option<u64>,
        pcm: &[u8],
    ) -> Result<AudioInfo> {
        let track = self.get_track(session_id, track_id).await?;
        let mut info = self.audio_info_for(&track).await?;
        let frame_bytes = usize::from(track.channels) * 2;
        if pcm.is_empty() || pcm.len() > MAX_AUDIO_BYTES || !pcm.len().is_multiple_of(frame_bytes) {
            return Err(DataError::invalid(
                "Audio must contain complete PCM16 frames between 1 byte and 8 MiB",
            ));
        }
        let frames = (pcm.len() / frame_bytes) as u64;
        if let Some(expected) = expected_frames
            && expected != info.frame_count
        {
            if expected < info.frame_count
                && expected
                    .checked_add(frames)
                    .is_some_and(|end| end <= info.frame_count)
            {
                let (_, previous) = self
                    .read_audio(session_id, track_id, expected, frames)
                    .await?;
                if previous == pcm {
                    return Ok(info);
                }
            }
            return Err(DataError::conflict());
        }
        let end = info
            .frame_count
            .checked_add(frames)
            .filter(|end| *end <= crate::MAX_SAFE_INTEGER / frame_bytes as u64)
            .ok_or_else(|| DataError::invalid("Audio is too long"))?;
        let id = uuid::Uuid::new_v4().to_string();
        let relative = format!("{id}.pcm");
        let partial = self.chunk_path(&format!("{id}.partial"))?;
        let path = self.chunk_path(&relative)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)?;
        if let Err(error) = file.write_all(pcm).and_then(|_| file.sync_all()) {
            let _ = std::fs::remove_file(&partial);
            return Err(error.into());
        }
        drop(file);
        std::fs::rename(&partial, &path)?;
        #[cfg(unix)]
        File::open(&self.audio_root)?.sync_all()?;
        let result: Result<()> = async {
            let transaction = self.db.begin().await?;
            audio_chunk::ActiveModel { id:Set(id),session_id:Set(session_id.into()),track_id:Set(track_id.into()),
                start_frame:Set(info.frame_count as i64),frame_count:Set(frames as i64),byte_length:Set(pcm.len() as i64),relative_path:Set(relative) }
                .insert(&transaction).await?;
            Self::record_change(&transaction,"audio.appended",Some(session_id),serde_json::json!({"trackId":track_id,"startFrame":info.frame_count,"frameCount":frames})).await?;
            transaction.commit().await?;
            Ok(())
        }.await;
        // A commit error can have an uncertain outcome; recovery removes only unindexed files.
        result?;
        info.frame_count = end;
        info.byte_length = end * frame_bytes as u64;
        Ok(info)
    }
}

fn audio_length(frames: u64, channels: u16) -> Result<u64> {
    frames
        .checked_mul(u64::from(channels) * 2)
        .filter(|bytes| channels > 0 && *bytes <= crate::MAX_SAFE_INTEGER)
        .ok_or_else(|| {
            DataError::new(
                "audio_corrupt",
                "The audio length exceeds the exact JSON integer range",
            )
        })
}

#[async_trait::async_trait]
impl AudioStore for SqliteRepository {
    async fn append_audio(
        &self,
        session_id: &str,
        track_id: &str,
        expected_frames: Option<u64>,
        pcm: &[u8],
    ) -> Result<AudioInfo> {
        let _writer = self.writer.lock().await;
        self.append_audio_inner(session_id, track_id, expected_frames, pcm)
            .await
    }

    async fn import_audio(
        &self,
        session_id: &str,
        track_id: &str,
        wav: &Path,
    ) -> Result<AudioInfo> {
        validation::id(session_id)?;
        validation::text(track_id, "Track ID", 128)?;
        let mut reader = hound::WavReader::open(wav)
            .map_err(|_| DataError::new("invalid_audio", "The WAV file could not be read"))?;
        let spec = reader.spec();
        if spec.sample_format != hound::SampleFormat::Int
            || spec.bits_per_sample != 16
            || spec.channels == 0
            || spec.channels > 8
        {
            return Err(DataError::new(
                "invalid_audio",
                "WAV import requires interleaved PCM16 audio with 1–8 channels",
            ));
        }
        let _writer = self.writer.lock().await;
        let mut track = match self.get_track(session_id, track_id).await {
            Ok(track) => track,
            Err(error) if error.code == "not_found" => Track {
                session_id: session_id.into(),
                id: track_id.into(),
                label: String::new(),
                sample_rate: spec.sample_rate,
                channels: spec.channels,
                metadata: serde_json::Value::Null,
            },
            Err(error) => return Err(error),
        };
        track.sample_rate = spec.sample_rate;
        track.channels = spec.channels;
        validation::track(&track)?;
        let transaction = self.db.begin().await?;
        Self::save_track_in(&transaction, &track).await?;
        transaction.commit().await?;
        let mut offset = 0;
        let mut buffer = Vec::with_capacity(1024 * 1024);
        for sample in reader.samples::<i16>() {
            let sample = sample.map_err(|_| {
                DataError::new("invalid_audio", "WAV sample data is truncated or invalid")
            })?;
            buffer.extend_from_slice(&sample.to_le_bytes());
            if buffer.len()
                >= 1024 * 1024 / (usize::from(spec.channels) * 2) * (usize::from(spec.channels) * 2)
            {
                self.append_audio_inner(session_id, track_id, Some(offset), &buffer)
                    .await?;
                offset += (buffer.len() / (usize::from(spec.channels) * 2)) as u64;
                buffer.clear();
            }
        }
        if !buffer.is_empty() {
            self.append_audio_inner(session_id, track_id, Some(offset), &buffer)
                .await?;
            offset += (buffer.len() / (usize::from(spec.channels) * 2)) as u64;
        }
        let info = self.audio_info(session_id, track_id).await?;
        if info.frame_count != offset {
            return Err(DataError::new(
                "audio_content_conflict",
                "Stored audio is longer than this WAV import",
            ));
        }
        Ok(info)
    }

    async fn audio_info(&self, session_id: &str, track_id: &str) -> Result<AudioInfo> {
        let track = self.get_track(session_id, track_id).await?;
        self.audio_info_for(&track).await
    }

    async fn audio_list(&self, session_id: &str) -> Result<Vec<AudioInfo>> {
        let mut infos = Vec::new();
        for track in self.list_tracks(session_id).await? {
            infos.push(self.audio_info_for(&track).await?);
        }
        Ok(infos)
    }

    async fn read_audio(
        &self,
        session_id: &str,
        track_id: &str,
        start_frame: u64,
        frame_count: u64,
    ) -> Result<(AudioReceipt, Vec<u8>)> {
        let info = self.audio_info(session_id, track_id).await?;
        let end = start_frame
            .checked_add(frame_count)
            .filter(|end| *end <= info.frame_count)
            .ok_or_else(|| {
                DataError::new(
                    "range_unavailable",
                    "The requested audio range is not committed",
                )
            })?;
        let frame_bytes = u64::from(info.channels) * 2;
        let byte_length = frame_count
            .checked_mul(frame_bytes)
            .filter(|length| *length <= MAX_AUDIO_BYTES as u64)
            .ok_or_else(|| DataError::invalid("An audio read is limited to 8 MiB"))?
            as usize;
        let mut bytes = Vec::with_capacity(byte_length);
        if frame_count > 0 {
            let chunks = audio_chunk::Entity::find()
                .filter(audio_chunk::Column::SessionId.eq(session_id))
                .filter(audio_chunk::Column::TrackId.eq(track_id))
                .filter(audio_chunk::Column::StartFrame.lt(end as i64))
                .filter(
                    sea_orm::sea_query::Expr::col(audio_chunk::Column::StartFrame)
                        .add(sea_orm::sea_query::Expr::col(
                            audio_chunk::Column::FrameCount,
                        ))
                        .gt(start_frame as i64),
                )
                .order_by_asc(audio_chunk::Column::StartFrame)
                .all(&self.db)
                .await?;
            let mut cursor = start_frame;
            for chunk in chunks {
                let chunk_start = chunk.start_frame as u64;
                let chunk_end = chunk_start + chunk.frame_count as u64;
                if chunk_start > cursor || chunk_end <= cursor {
                    return Err(DataError::new(
                        "audio_corrupt",
                        "Audio index contains a gap",
                    ));
                }
                let path = self.chunk_path(&chunk.relative_path)?;
                let mut file = File::open(path).map_err(|_| {
                    DataError::new("audio_corrupt", "A committed audio chunk is unavailable")
                })?;
                if file.metadata()?.len() != chunk.byte_length as u64 {
                    return Err(DataError::new(
                        "audio_corrupt",
                        "A committed audio chunk has an invalid length",
                    ));
                }
                let read_end = std::cmp::min(end, chunk_end);
                let count = ((read_end - cursor) * frame_bytes) as usize;
                file.seek(SeekFrom::Start((cursor - chunk_start) * frame_bytes))?;
                let old_len = bytes.len();
                bytes.resize(old_len + count, 0);
                file.read_exact(&mut bytes[old_len..]).map_err(|_| {
                    DataError::new("audio_corrupt", "A committed audio chunk is truncated")
                })?;
                cursor = read_end;
            }
            if cursor != end || bytes.len() != byte_length {
                return Err(DataError::new(
                    "audio_corrupt",
                    "Audio index does not cover the requested range",
                ));
            }
        }
        Ok((
            AudioReceipt {
                sample_rate: info.sample_rate,
                channels: info.channels,
                start_frame,
                frame_count,
                byte_length,
            },
            bytes,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audio_metadata_lengths_stay_within_exact_json_integer_range() {
        assert_eq!(
            audio_length(9_007_199_254_740_991 / 16, 8).unwrap(),
            (9_007_199_254_740_991 / 16) * 16
        );
        assert!(audio_length(9_007_199_254_740_991 / 16 + 1, 8).is_err());
        assert!(audio_length(9_007_199_254_740_992, 1).is_err());
        assert!(audio_length(u64::MAX, 8).is_err());
    }
}
