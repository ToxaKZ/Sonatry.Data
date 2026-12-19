mod support;
use sonatry_data::{AudioStore, DataRepository, SqliteRepository, models::*};
use support::*;

#[tokio::test]
async fn reopening_detects_an_index_gap_without_blocking_other_meetings() {
    use sea_orm::{ConnectionTrait, Database};

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("store.db");
    let store = SqliteRepository::open(&path, None).await.unwrap();
    let damaged = session(&store).await;
    let healthy = session(&store).await;
    let pcm = [7; 320];
    for session_id in [&damaged, &healthy] {
        for start in [0, 160] {
            store
                .append_audio(session_id, "audio", Some(start), &pcm)
                .await
                .unwrap();
        }
    }
    store.close().await.unwrap();
    drop(store);

    let db = Database::connect(format!("sqlite://{}", path.display()))
        .await
        .unwrap();
    db.execute_unprepared(&format!(
        "UPDATE audio_chunks SET start_frame = 161 WHERE session_id = '{damaged}' AND start_frame = 160"
    )).await.unwrap();
    db.close().await.unwrap();

    let store = SqliteRepository::open(&path, None).await.unwrap();
    assert_eq!(
        store.audio_info(&damaged, "audio").await.unwrap_err().code,
        "audio_corrupt"
    );
    assert_eq!(
        store
            .append_audio(&damaged, "audio", None, &pcm)
            .await
            .unwrap_err()
            .code,
        "audio_corrupt"
    );
    assert_eq!(
        store
            .append_audio(&healthy, "audio", Some(320), &pcm)
            .await
            .unwrap()
            .frame_count,
        480
    );
}

#[tokio::test]
async fn committed_ranges_are_readable_while_appending_and_after_recovery() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("store.db");
    let store = SqliteRepository::open(&path, None).await.unwrap();
    let session_id = session(&store).await;
    let pcm_a: Vec<_> = (0_i16..100).flat_map(i16::to_le_bytes).collect();
    let pcm_b: Vec<_> = (100_i16..200).flat_map(i16::to_le_bytes).collect();
    let info = store
        .append_audio(&session_id, "audio", Some(0), &pcm_a)
        .await
        .unwrap();
    assert_eq!(info.frame_count, 100);
    assert_eq!(
        store
            .append_audio(&session_id, "audio", Some(0), &pcm_a)
            .await
            .unwrap()
            .frame_count,
        100
    );
    assert_eq!(
        store
            .append_audio(&session_id, "audio", Some(0), &pcm_b)
            .await
            .unwrap_err()
            .code,
        "revision_conflict"
    );
    assert_eq!(
        store
            .read_audio(&session_id, "audio", 0, 100)
            .await
            .unwrap()
            .1,
        pcm_a
    );
    assert_eq!(
        store
            .read_audio(&session_id, "audio", 90, 20)
            .await
            .unwrap_err()
            .code,
        "range_unavailable"
    );
    store
        .append_audio(&session_id, "audio", Some(100), &pcm_b)
        .await
        .unwrap();
    let (receipt, bytes) = store
        .read_audio(&session_id, "audio", 90, 20)
        .await
        .unwrap();
    assert_eq!(receipt.byte_length, 40);
    assert_eq!(receipt.frame_count, 20);
    assert_eq!(
        bytes,
        pcm_a[180..]
            .iter()
            .chain(&pcm_b[..20])
            .copied()
            .collect::<Vec<_>>()
    );
    let transcript = segment(&session_id, "Сохраняем текст при повреждении аудио");
    store
        .commit(WriteBatch {
            segments: vec![SegmentWrite {
                segment: transcript.clone(),
                expected_revision: 0,
            }],
            ..WriteBatch::default()
        })
        .await
        .unwrap();
    store.close().await.unwrap();
    drop(store);
    let audio_root = std::fs::read_dir(path.with_extension("audio"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let partial = audio_root.join(format!("{}.partial", id()));
    let orphan = audio_root.join(format!("{}.pcm", id()));
    std::fs::write(&partial, b"partial").unwrap();
    std::fs::write(&orphan, b"orphan").unwrap();
    let unrelated = audio_root.join("keep.txt");
    std::fs::write(&unrelated, b"keep").unwrap();
    let store = SqliteRepository::open(&path, None).await.unwrap();
    assert_eq!(store.recovery.removed_orphan_files, 2);
    assert!(unrelated.exists());
    assert!(!partial.exists());
    assert!(!orphan.exists());
    assert_eq!(
        store
            .audio_info(&session_id, "audio")
            .await
            .unwrap()
            .frame_count,
        200
    );
    store.close().await.unwrap();
    drop(store);
    let committed = std::fs::read_dir(&audio_root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|file| file.extension().is_some_and(|ext| ext == "pcm"))
        .unwrap();
    std::fs::write(committed, b"damaged").unwrap();
    let store = SqliteRepository::open(&path, None).await.unwrap();
    assert_eq!(store.recovery.unavailable_chunks, 1);
    assert_eq!(
        store
            .read_audio(&session_id, "audio", 0, 200)
            .await
            .unwrap_err()
            .code,
        "audio_corrupt"
    );
    assert_eq!(
        store
            .segment(&session_id, &transcript.segment_id, None)
            .await
            .unwrap(),
        transcript
    );
}

#[tokio::test]
async fn wav_import_uses_real_header_and_is_idempotent() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("stereo.wav");
    let samples: Vec<i16> = (0..24000)
        .map(|sample| ((sample % 400) - 200) as i16)
        .collect();
    let mut wav = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for sample in &samples {
        wav.write_sample(*sample).unwrap();
    }
    wav.finalize().unwrap();
    let store = SqliteRepository::open(&directory.path().join("store.db"), None)
        .await
        .unwrap();
    let session_id = session(&store).await;
    let first = store
        .import_audio(&session_id, "audio", &path)
        .await
        .unwrap();
    assert_eq!(first.sample_rate, 48000);
    assert_eq!(first.channels, 2);
    assert_eq!(first.frame_count, 12000);
    assert_eq!(
        store
            .import_audio(&session_id, "audio", &path)
            .await
            .unwrap()
            .frame_count,
        12000
    );
    let (_, bytes) = store
        .read_audio(&session_id, "audio", 0, 12000)
        .await
        .unwrap();
    assert_eq!(
        bytes,
        samples
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect::<Vec<_>>()
    );
    let mut track = store.tracks(&session_id).await.unwrap().remove(0);
    track.sample_rate = 16000;
    assert_eq!(
        store.put_track(track).await.unwrap_err().code,
        "audio_format_conflict"
    );
    assert_eq!(
        store
            .append_audio(&session_id, "audio", None, &[0, 0])
            .await
            .unwrap_err()
            .code,
        "invalid_input"
    );
    store.delete_session(&session_id).await.unwrap();
    assert!(
        store
            .sessions(PageQuery::default())
            .await
            .unwrap()
            .items
            .is_empty()
    );
}
