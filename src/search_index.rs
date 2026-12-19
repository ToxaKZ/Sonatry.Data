use crate::{
    Result,
    models::{Page, SearchHit, SearchQuery},
};
use async_trait::async_trait;

#[async_trait]
pub trait SearchIndex: Send + Sync {
    async fn search(&self, query: SearchQuery) -> Result<Page<SearchHit>>;
}
