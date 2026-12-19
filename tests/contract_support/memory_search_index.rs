use async_trait::async_trait;
use sonatry_data::{
    DataError, Result, SearchIndex,
    models::{Page, SearchHit, SearchQuery, Segment},
};

// Test-only literal-term index; it deliberately does not claim SQLite FTS5 syntax or ranking.
pub struct MemorySearchIndex(pub Vec<Segment>);

#[async_trait]
impl SearchIndex for MemorySearchIndex {
    async fn search(&self, query: SearchQuery) -> Result<Page<SearchHit>> {
        if query.query.is_empty()
            || !query.query.chars().all(char::is_alphanumeric)
            || !(1..=500).contains(&query.page.limit)
        {
            return Err(DataError::invalid(
                "The test index accepts a single literal word and pages of 1–500",
            ));
        }
        let term = query.query.to_lowercase();
        let mut matched: Vec<_> = self
            .0
            .iter()
            .filter(|segment| {
                query
                    .session_id
                    .as_ref()
                    .is_none_or(|session| *session == segment.session_id)
                    && segment
                        .text
                        .split(|character: char| !character.is_alphanumeric())
                        .any(|word| word.to_lowercase() == term)
            })
            .collect();
        matched.sort_by(|a, b| {
            a.start_us
                .cmp(&b.start_us)
                .then(a.track_id.cmp(&b.track_id))
                .then(a.segment_id.cmp(&b.segment_id))
        });
        let items: Vec<_> = matched
            .into_iter()
            .skip(query.page.offset as usize)
            .take(query.page.limit as usize + 1)
            .map(|segment| SearchHit {
                segment: segment.clone(),
                snippet: segment.text.clone(),
                rank: 0.0,
            })
            .collect();
        let next_offset = if items.len() > query.page.limit as usize {
            query.page.offset.checked_add(query.page.limit)
        } else {
            None
        };
        Ok(Page {
            items: items.into_iter().take(query.page.limit as usize).collect(),
            next_offset,
        })
    }
}
