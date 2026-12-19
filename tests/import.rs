mod support;
use sonatry_data::{DataRepository, SqliteRepository, models::*};
use support::*;

#[tokio::test]
async fn explicit_import_preserves_known_revisions_without_inventing_history() {
    let directory = tempfile::tempdir().unwrap();
    let store = SqliteRepository::open(&directory.path().join("store.db"), None)
        .await
        .unwrap();
    let session_id = session(&store).await;
    let mut segment = segment(&session_id, "Imported current text");
    segment.revision = 4;
    let mut document = document(&session_id, "personal", "task", 3);
    let batch = WriteBatch {
        segments: vec![SegmentWrite {
            segment: segment.clone(),
            expected_revision: 0,
        }],
        artifacts: vec![ArtifactWrite {
            artifact: artifact(
                &session_id,
                "personal",
                vec![source(&segment, "primary")],
                9,
            ),
            expected_version: None,
        }],
        documents: vec![DocumentWrite {
            document: document.clone(),
            expected_revision: 0,
        }],
    };
    assert_eq!(
        store.commit(batch.clone()).await.unwrap_err().code,
        "revision_conflict"
    );
    store.import(batch.clone()).await.unwrap();
    assert_eq!(
        store
            .segment(&session_id, &segment.segment_id, None)
            .await
            .unwrap()
            .revision,
        4
    );
    assert_eq!(
        store
            .segment(&session_id, &segment.segment_id, Some(1))
            .await
            .unwrap_err()
            .code,
        "not_found"
    );
    assert_eq!(
        store
            .document("personal", "obligation", "task")
            .await
            .unwrap()
            .revision,
        3
    );
    assert_eq!(
        store.import(batch).await.unwrap_err().code,
        "revision_conflict"
    );
    segment.revision = 5;
    document.revision = 4;
    store
        .commit(WriteBatch {
            segments: vec![SegmentWrite {
                segment,
                expected_revision: 4,
            }],
            documents: vec![DocumentWrite {
                document,
                expected_revision: 3,
            }],
            ..WriteBatch::default()
        })
        .await
        .unwrap();
    let absent = support::segment(&session_id, "Must roll back");
    let missing = SourceReference {
        segment_id: id(),
        revision: 2,
        role: "primary".into(),
    };
    assert_eq!(
        store
            .import(WriteBatch {
                segments: vec![SegmentWrite {
                    segment: absent.clone(),
                    expected_revision: 0
                }],
                artifacts: vec![ArtifactWrite {
                    artifact: artifact(&session_id, "personal", vec![missing], 1),
                    expected_version: None
                }],
                ..WriteBatch::default()
            })
            .await
            .unwrap_err()
            .code,
        "invalid_source"
    );
    assert_eq!(
        store
            .segment(&session_id, &absent.segment_id, None)
            .await
            .unwrap_err()
            .code,
        "not_found"
    );
}

#[tokio::test]
async fn imported_result_order_preserves_latest_write_even_with_backdated_timestamps() {
    let directory = tempfile::tempdir().unwrap();
    let store = SqliteRepository::open(&directory.path().join("store.db"), None)
        .await
        .unwrap();
    let session_id = session(&store).await;
    let segment = segment(&session_id, "Current text");
    let mut first = artifact(
        &session_id,
        "personal",
        vec![source(&segment, "primary")],
        1,
    );
    first.created_at = "2026-11-27T10:00:00Z".into();
    let mut second = first.clone();
    second.id = id();
    second.created_at = "2026-11-26T10:00:00Z".into();
    store
        .import(WriteBatch {
            segments: vec![SegmentWrite {
                segment: segment.clone(),
                expected_revision: 0,
            }],
            artifacts: vec![
                ArtifactWrite {
                    artifact: first,
                    expected_version: None,
                },
                ArtifactWrite {
                    artifact: second.clone(),
                    expected_version: None,
                },
            ],
            ..WriteBatch::default()
        })
        .await
        .unwrap();
    assert_eq!(
        store
            .latest_artifact(&session_id, "personal", "translation")
            .await
            .unwrap()
            .unwrap()
            .id,
        second.id
    );
    assert_eq!(
        store
            .artifacts(artifacts("personal", vec![source(&segment, "primary")]))
            .await
            .unwrap()
            .items[0]
            .id,
        second.id
    );
}
