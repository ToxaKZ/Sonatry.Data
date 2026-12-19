mod support;
use sonatry_data::{DataRepository, SearchIndex, SqliteRepository, models::*};
use support::*;

#[tokio::test]
async fn revisions_fts_atomic_documents_and_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("store.db");
    let store = SqliteRepository::open(&path, None).await.unwrap();
    let session_id = session(&store).await;
    let original = segment(&session_id, "Русская встреча о проекте");
    let derived = artifact(
        &session_id,
        "personal",
        vec![source(&original, "primary")],
        1,
    );
    let note = document(&session_id, "personal", "task-1", 1);
    store
        .commit(WriteBatch {
            segments: vec![SegmentWrite {
                segment: original.clone(),
                expected_revision: 0,
            }],
            artifacts: vec![ArtifactWrite {
                artifact: derived.clone(),
                expected_version: Some(0),
            }],
            documents: vec![DocumentWrite {
                document: note.clone(),
                expected_revision: 0,
            }],
        })
        .await
        .unwrap();
    assert_eq!(
        store.search(search("Русская")).await.unwrap().items[0].segment,
        original
    );
    let before = store.changes(0, 500).await.unwrap().len();
    let mut changed = original.clone();
    changed.revision = 2;
    changed.text = "Обновлённый результат распознавания".into();
    let mut bad_note = note.clone();
    bad_note.revision = 2;
    let error = store
        .commit(WriteBatch {
            segments: vec![SegmentWrite {
                segment: changed.clone(),
                expected_revision: 1,
            }],
            artifacts: vec![],
            documents: vec![DocumentWrite {
                document: bad_note,
                expected_revision: 0,
            }],
        })
        .await
        .unwrap_err();
    assert_eq!(error.code, "revision_conflict");
    assert_eq!(store.changes(0, 500).await.unwrap().len(), before);
    assert_eq!(
        store
            .segment(&session_id, &original.segment_id, None)
            .await
            .unwrap(),
        original
    );
    assert_eq!(
        store.search(search("Русская")).await.unwrap().items.len(),
        1
    );
    assert!(
        store
            .search(search("Обновлённый"))
            .await
            .unwrap()
            .items
            .is_empty()
    );
    store
        .commit(WriteBatch {
            segments: vec![SegmentWrite {
                segment: changed.clone(),
                expected_revision: 1,
            }],
            ..WriteBatch::default()
        })
        .await
        .unwrap();
    assert!(
        store
            .search(search("Русская"))
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(
        store
            .search(search("Обновлённый"))
            .await
            .unwrap()
            .items
            .len(),
        1
    );
    assert_eq!(
        store
            .segment(&session_id, &original.segment_id, Some(1))
            .await
            .unwrap(),
        original
    );
    store.close().await.unwrap();
    drop(store);
    let reopened = SqliteRepository::open(&path, None).await.unwrap();
    assert_eq!(
        reopened
            .segment(&session_id, &original.segment_id, None)
            .await
            .unwrap(),
        changed
    );
    assert_eq!(
        reopened
            .document("personal", "obligation", "task-1")
            .await
            .unwrap(),
        note
    );
    assert_eq!(
        reopened
            .latest_artifact(&session_id, "personal", "translation")
            .await
            .unwrap()
            .unwrap()
            .id,
        derived.id
    );
    reopened.clear_artifacts(&session_id).await.unwrap();
    assert!(
        reopened
            .artifacts(artifacts("personal", vec![]))
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(
        reopened
            .segment(&session_id, &original.segment_id, None)
            .await
            .unwrap(),
        changed
    );
    assert_eq!(
        reopened
            .document("personal", "obligation", "task-1")
            .await
            .unwrap(),
        note
    );
    reopened
        .clear_documents(&session_id, "personal", Some("obligation"))
        .await
        .unwrap();
    assert_eq!(
        reopened
            .document("personal", "obligation", "task-1")
            .await
            .unwrap_err()
            .code,
        "not_found"
    );
}

#[tokio::test]
async fn source_queries_are_exact_scoped_and_select_latest_before_paging() {
    let directory = tempfile::tempdir().unwrap();
    let store = SqliteRepository::open(&directory.path().join("store.db"), None)
        .await
        .unwrap();
    let session_id = session(&store).await;
    let a = segment(&session_id, "Первая реплика");
    let b = segment(&session_id, "Вторая реплика");
    store
        .commit(WriteBatch {
            segments: vec![
                SegmentWrite {
                    segment: a.clone(),
                    expected_revision: 0,
                },
                SegmentWrite {
                    segment: b.clone(),
                    expected_revision: 0,
                },
            ],
            ..WriteBatch::default()
        })
        .await
        .unwrap();
    let mut writes = Vec::new();
    let mut expected_latest = String::new();
    for version in 1..=150 {
        let item = artifact(
            &session_id,
            "personal",
            vec![source(&a, "primary"), source(&b, "context")],
            version,
        );
        expected_latest = item.id.clone();
        writes.push(ArtifactWrite {
            artifact: item,
            expected_version: None,
        });
    }
    let b_item = artifact(&session_id, "personal", vec![source(&b, "primary")], 1);
    writes.push(ArtifactWrite {
        artifact: b_item.clone(),
        expected_version: None,
    });
    writes.push(ArtifactWrite {
        artifact: artifact(&session_id, "work", vec![source(&a, "primary")], 999),
        expected_version: None,
    });
    store
        .commit(WriteBatch {
            artifacts: writes,
            ..WriteBatch::default()
        })
        .await
        .unwrap();
    let found_a = store
        .artifacts(artifacts("personal", vec![source(&a, "primary")]))
        .await
        .unwrap();
    assert_eq!(found_a.items.len(), 1);
    assert_eq!(found_a.items[0].id, expected_latest);
    let found_b = store
        .artifacts(artifacts("personal", vec![source(&b, "primary")]))
        .await
        .unwrap();
    assert_eq!(found_b.items.len(), 1);
    assert_eq!(found_b.items[0].id, b_item.id);
    let mut page_query = artifacts(
        "personal",
        vec![source(&a, "primary"), source(&b, "primary")],
    );
    page_query.page.limit = 1;
    let first = store.artifacts(page_query.clone()).await.unwrap();
    assert_eq!(first.items.len(), 1);
    assert_eq!(first.next_offset, Some(1));
    page_query.page.offset = 1;
    let second = store.artifacts(page_query).await.unwrap();
    assert_eq!(second.items[0].id, b_item.id);
    assert_eq!(second.next_offset, None);
    let foreign_session = session(&store).await;
    let foreign = artifact(&foreign_session, "personal", vec![source(&a, "primary")], 1);
    assert_eq!(
        store
            .commit(WriteBatch {
                artifacts: vec![ArtifactWrite {
                    artifact: foreign,
                    expected_version: None
                }],
                ..WriteBatch::default()
            })
            .await
            .unwrap_err()
            .code,
        "invalid_source"
    );
}

#[tokio::test]
async fn one_owner_and_legacy_schema_protection() {
    use sea_orm::{ConnectionTrait, Database};
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("store.db");
    let store = SqliteRepository::open(&path, None).await.unwrap();
    assert_eq!(
        SqliteRepository::open(&path, None)
            .await
            .err()
            .unwrap()
            .code,
        "store_in_use"
    );
    store.close().await.unwrap();
    SqliteRepository::open(&path, None)
        .await
        .unwrap()
        .close()
        .await
        .unwrap();
    let legacy = directory.path().join("legacy.db");
    let db = Database::connect(format!("sqlite://{}?mode=rwc", legacy.display()))
        .await
        .unwrap();
    db.execute_unprepared("CREATE TABLE sessions(id TEXT PRIMARY KEY,snapshot TEXT); CREATE TABLE segments(id TEXT,json TEXT); PRAGMA user_version=5;").await.unwrap();
    db.close().await.unwrap();
    let before = std::fs::read(&legacy).unwrap();
    assert_eq!(
        SqliteRepository::open(&legacy, None)
            .await
            .err()
            .unwrap()
            .code,
        "incompatible_schema"
    );
    assert_eq!(std::fs::read(&legacy).unwrap(), before);
}
