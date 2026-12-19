use super::SqliteRepository;
use crate::{DataRepository, Result, models::*};

#[async_trait::async_trait]
impl DataRepository for SqliteRepository {
    async fn put_session(&self, value: Session, expected: Option<u32>) -> Result<Session> {
        self.save_session(value, expected).await
    }
    async fn session(&self, id: &str) -> Result<Session> {
        self.get_session(id).await
    }
    async fn sessions(&self, page: PageQuery) -> Result<Page<Session>> {
        self.list_sessions(page).await
    }
    async fn delete_session(&self, id: &str) -> Result<()> {
        self.remove_session(id).await
    }
    async fn put_track(&self, value: Track) -> Result<Track> {
        self.save_track(value).await
    }
    async fn tracks(&self, session_id: &str) -> Result<Vec<Track>> {
        self.list_tracks(session_id).await
    }
    async fn commit(&self, batch: WriteBatch) -> Result<()> {
        self.commit_batch(batch, false).await
    }
    async fn import(&self, batch: WriteBatch) -> Result<()> {
        self.commit_batch(batch, true).await
    }
    async fn segment(&self, session_id: &str, id: &str, revision: Option<u32>) -> Result<Segment> {
        self.get_segment(session_id, id, revision).await
    }
    async fn segments(&self, query: SegmentQuery) -> Result<Page<Segment>> {
        self.list_segments(query).await
    }
    async fn artifacts(&self, query: ArtifactQuery) -> Result<Page<Artifact>> {
        self.list_artifacts(query).await
    }
    async fn latest_artifact(
        &self,
        session_id: &str,
        scope: &str,
        kind: &str,
    ) -> Result<Option<Artifact>> {
        self.get_latest_artifact(session_id, scope, kind).await
    }
    async fn clear_artifacts(&self, session_id: &str) -> Result<()> {
        self.remove_artifacts(session_id).await
    }
    async fn document(&self, scope: &str, kind: &str, id: &str) -> Result<Document> {
        self.get_document(scope, kind, id).await
    }
    async fn documents(&self, query: DocumentQuery) -> Result<Page<Document>> {
        self.list_documents(query).await
    }
    async fn clear_documents(
        &self,
        session_id: &str,
        scope: &str,
        kind: Option<&str>,
    ) -> Result<()> {
        self.remove_documents(session_id, scope, kind).await
    }
    async fn changes(&self, after: u64, limit: u64) -> Result<Vec<Change>> {
        self.list_changes(after, limit).await
    }
}
