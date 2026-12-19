mod support;
use sonatry_data::{DataRepository, SqliteRepository, models::*};
use support::*;

#[tokio::test]
async fn concurrent_compare_and_swap_accepts_one_writer() {
    let directory = tempfile::tempdir().unwrap();
    let store = SqliteRepository::open(&directory.path().join("store.db"), None)
        .await
        .unwrap();
    let session_id = session(&store).await;
    let original = document(&session_id, "personal", "task", 1);
    store
        .commit(WriteBatch {
            documents: vec![DocumentWrite {
                document: original.clone(),
                expected_revision: 0,
            }],
            ..WriteBatch::default()
        })
        .await
        .unwrap();
    let mut a = original.clone();
    a.revision = 2;
    a.payload = serde_json::json!({"status":"accepted"});
    let mut b = original;
    b.revision = 2;
    b.payload = serde_json::json!({"status":"rejected"});
    let batch_a = WriteBatch {
        documents: vec![DocumentWrite {
            document: a,
            expected_revision: 1,
        }],
        ..WriteBatch::default()
    };
    let batch_b = WriteBatch {
        documents: vec![DocumentWrite {
            document: b,
            expected_revision: 1,
        }],
        ..WriteBatch::default()
    };
    let (a, b) = tokio::join!(store.commit(batch_a), store.commit(batch_b));
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    assert_eq!(a.err().or(b.err()).unwrap().code, "revision_conflict");
    assert_eq!(
        store
            .document("personal", "obligation", "task")
            .await
            .unwrap()
            .revision,
        2
    );
}
