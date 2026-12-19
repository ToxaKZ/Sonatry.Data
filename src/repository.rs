use crate::{Result, models::*};
use async_trait::async_trait;

#[async_trait]
pub trait DataRepository: Send + Sync {
    async fn put_session(
        &self,
        session: Session,
        expected_revision: Option<u32>,
    ) -> Result<Session>;
    async fn session(&self, id: &str) -> Result<Session>;
    async fn sessions(&self, page: PageQuery) -> Result<Page<Session>>;
    async fn delete_session(&self, id: &str) -> Result<()>;
    async fn put_track(&self, track: Track) -> Result<Track>;
    async fn tracks(&self, session_id: &str) -> Result<Vec<Track>>;
    async fn commit(&self, batch: WriteBatch) -> Result<()>;
    /// Seeds absent segment/document keys at their actual imported revision, atomically.
    async fn import(&self, batch: WriteBatch) -> Result<()>;
    async fn segment(&self, session_id: &str, id: &str, revision: Option<u32>) -> Result<Segment>;
    async fn segments(&self, query: SegmentQuery) -> Result<Page<Segment>>;
    async fn artifacts(&self, query: ArtifactQuery) -> Result<Page<Artifact>>;
    async fn latest_artifact(
        &self,
        session_id: &str,
        scope_id: &str,
        kind: &str,
    ) -> Result<Option<Artifact>>;
    async fn clear_artifacts(&self, session_id: &str) -> Result<()>;
    async fn document(&self, scope_id: &str, kind: &str, id: &str) -> Result<Document>;
    async fn documents(&self, query: DocumentQuery) -> Result<Page<Document>>;
    async fn clear_documents(
        &self,
        session_id: &str,
        scope_id: &str,
        kind: Option<&str>,
    ) -> Result<()>;
    async fn changes(&self, after: u64, limit: u64) -> Result<Vec<Change>>;
}
