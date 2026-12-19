mod contract_support;

use std::path::Path;

use contract_support::{
    fixture::Fixture, memory_audio_store::MemoryAudioStore, memory_search_index::MemorySearchIndex,
};
use sonatry_data::{AudioStore, SearchIndex, SqliteRepository, models::*};

fn pcm(samples: &[i16]) -> Vec<u8> {
    samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect()
}

async fn audio_caller(store: &dyn AudioStore, session_id: &str, wav: &Path, wav_pcm: &[u8]) {
    let first = pcm(&[10, -10, 20, -20]);
    let next = pcm(&[30, -30, 40, -40]);
    let info = store
        .append_audio(session_id, "audio", Some(0), &first)
        .await
        .unwrap();
    assert_eq!(
        (
            info.sample_rate,
            info.channels,
            info.frame_count,
            info.format.as_str()
        ),
        (48000, 2, 2, "pcm_s16le")
    );
    assert_eq!(
        store
            .append_audio(session_id, "audio", Some(0), &first)
            .await
            .unwrap()
            .frame_count,
        2
    );
    assert_eq!(
        store
            .append_audio(session_id, "audio", Some(0), &next)
            .await
            .unwrap_err()
            .code,
        "revision_conflict"
    );
    assert_eq!(
        store
            .read_audio(session_id, "audio", 1, 2)
            .await
            .unwrap_err()
            .code,
        "range_unavailable"
    );
    store
        .append_audio(session_id, "audio", Some(2), &next)
        .await
        .unwrap();
    let (receipt, bytes) = store.read_audio(session_id, "audio", 1, 2).await.unwrap();
    assert_eq!(
        (
            receipt.sample_rate,
            receipt.channels,
            receipt.start_frame,
            receipt.frame_count,
            receipt.byte_length
        ),
        (48000, 2, 1, 2, 8)
    );
    assert_eq!(bytes, pcm(&[20, -20, 30, -30]));
    assert_eq!(
        store
            .audio_info(session_id, "audio")
            .await
            .unwrap()
            .byte_length,
        16
    );
    assert_eq!(store.audio_list(session_id).await.unwrap().len(), 2);
    assert_eq!(
        store
            .import_audio(session_id, "imported", wav)
            .await
            .unwrap()
            .frame_count,
        3
    );
    assert_eq!(
        store
            .import_audio(session_id, "imported", wav)
            .await
            .unwrap()
            .frame_count,
        3
    );
    assert_eq!(
        store
            .read_audio(session_id, "imported", 0, 3)
            .await
            .unwrap()
            .1,
        wav_pcm
    );
}

async fn search_caller(index: &dyn SearchIndex, fixture: &Fixture) {
    let mut query = SearchQuery {
        query: "проект".into(),
        session_id: Some(fixture.session_id.clone()),
        page: PageQuery {
            offset: 0,
            limit: 1,
        },
    };
    let first = index.search(query.clone()).await.unwrap();
    assert_eq!(first.items.len(), 1);
    assert_eq!(first.items[0].segment, fixture.segments[0]);
    assert_eq!(first.next_offset, Some(1));
    assert!(!first.items[0].snippet.contains('<'));
    assert!(first.items[0].rank.is_finite());
    query.page.offset = 1;
    let second = index.search(query.clone()).await.unwrap();
    assert_eq!(second.items[0].segment, fixture.segments[1]);
    assert_eq!(second.next_offset, None);
    query.session_id = None;
    query.page = PageQuery::default();
    assert_eq!(index.search(query.clone()).await.unwrap().items.len(), 3);
    query.query = "несуществующееслово".into();
    assert!(index.search(query).await.unwrap().items.is_empty());
}

#[tokio::test]
async fn the_same_audio_caller_works_with_sqlite_and_memory_storage() {
    let directory = tempfile::tempdir().unwrap();
    let sqlite = SqliteRepository::open(&directory.path().join("store.db"), None)
        .await
        .unwrap();
    let fixture = Fixture::seed(&sqlite).await;
    let memory = MemoryAudioStore::new(fixture.tracks.clone());
    let samples = [100_i16, -100, 200, -200, 300, -300];
    let wav = directory.path().join("stereo.wav");
    let mut writer = hound::WavWriter::create(
        &wav,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for sample in samples {
        writer.write_sample(sample).unwrap();
    }
    writer.finalize().unwrap();
    for provider in [&sqlite as &dyn AudioStore, &memory] {
        audio_caller(provider, &fixture.session_id, &wav, &pcm(&samples)).await;
    }
    sqlite.close().await.unwrap();
}

#[tokio::test]
async fn the_same_search_caller_works_with_fts5_and_a_test_only_literal_index() {
    let directory = tempfile::tempdir().unwrap();
    let sqlite = SqliteRepository::open(&directory.path().join("store.db"), None)
        .await
        .unwrap();
    let fixture = Fixture::seed(&sqlite).await;
    let memory = MemorySearchIndex(fixture.segments.clone());
    for provider in [&sqlite as &dyn SearchIndex, &memory] {
        search_caller(provider, &fixture).await;
    }
    sqlite.close().await.unwrap();
}
