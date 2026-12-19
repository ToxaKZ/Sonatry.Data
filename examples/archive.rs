use sonatry_data::{AudioStore, DataRepository, SearchIndex, SqliteRepository, models::*};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("Usage: cargo run --example archive -- /path/to/archive.db")?;
    let store = SqliteRepository::open(std::path::Path::new(&path), None).await?;
    let session_id = uuid::Uuid::new_v4().to_string();
    let segment_id = uuid::Uuid::new_v4().to_string();
    store
        .put_session(
            serde_json::from_value(
                serde_json::json!({"id":session_id,"title":"Synthetic archive example"}),
            )?,
            Some(0),
        )
        .await?;
    store.put_track(serde_json::from_value(serde_json::json!({"sessionId":session_id,"id":"audio","sampleRate":16000,"channels":1}))?).await?;
    let segment: Segment = serde_json::from_value(
        serde_json::json!({"segmentId":segment_id,"sessionId":session_id,"trackId":"audio","startUs":0,"endUs":1000000,"text":"Проверяем быстрый поиск по русскому тексту","language":"ru","revision":1}),
    )?;
    store
        .commit(WriteBatch {
            segments: vec![SegmentWrite {
                segment,
                expected_revision: 0,
            }],
            ..WriteBatch::default()
        })
        .await?;
    let pcm: Vec<u8> = (0..16000)
        .flat_map(|frame| ((frame % 200 - 100) as i16).to_le_bytes())
        .collect();
    store
        .append_audio(&session_id, "audio", Some(0), &pcm)
        .await?;
    store.close().await?;
    let store = SqliteRepository::open(std::path::Path::new(&path), None).await?;
    let result = store
        .search(SearchQuery {
            query: "русскому".into(),
            session_id: Some(session_id.clone()),
            page: PageQuery::default(),
        })
        .await?;
    if result.items.len() != 1 {
        return Err("The persisted transcript was not found".into());
    }
    let (receipt, bytes) = store.read_audio(&session_id, "audio", 8000, 1600).await?;
    if bytes != pcm[16000..19200] {
        return Err("Persisted audio differs from the original range".into());
    }
    println!(
        "{}",
        serde_json::json!({"sessionId":session_id,"searchHits":result.items.len(),"audio":receipt,"reopened":true})
    );
    store.close().await?;
    Ok(())
}
