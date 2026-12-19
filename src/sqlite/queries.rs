use super::{SqliteRepository, decode, page_of};
use crate::{
    DataError, Result,
    entities::{artifact, change, document, segment, session, track},
    models::*,
    validation,
};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbBackend, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    Statement, Value,
};

impl SqliteRepository {
    pub(crate) async fn get_session(&self, id: &str) -> Result<Session> {
        validation::id(id)?;
        let row = session::Entity::find_by_id(id.to_owned())
            .one(&self.db)
            .await?
            .ok_or_else(|| DataError::missing("Session"))?;
        decode(&row.payload)
    }

    pub(crate) async fn list_sessions(&self, page: PageQuery) -> Result<Page<Session>> {
        validation::page(&page)?;
        let rows = session::Entity::find()
            .order_by_desc(session::Column::CreatedAt)
            .order_by_asc(session::Column::Id)
            .offset(page.offset)
            .limit(page.limit + 1)
            .all(&self.db)
            .await?;
        Ok(page_of(
            rows.into_iter()
                .map(|row| decode(&row.payload))
                .collect::<Result<_>>()?,
            &page,
        ))
    }

    pub(crate) async fn list_tracks(&self, session_id: &str) -> Result<Vec<Track>> {
        validation::id(session_id)?;
        track::Entity::find()
            .filter(track::Column::SessionId.eq(session_id))
            .order_by_asc(track::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .map(|row| decode(&row.payload))
            .collect()
    }

    pub(crate) async fn get_track(&self, session_id: &str, track_id: &str) -> Result<Track> {
        validation::id(session_id)?;
        validation::text(track_id, "Track ID", 128)?;
        let row = track::Entity::find_by_id((session_id.to_owned(), track_id.to_owned()))
            .one(&self.db)
            .await?
            .ok_or_else(|| DataError::missing("Track"))?;
        decode(&row.payload)
    }

    pub(crate) async fn get_segment(
        &self,
        session_id: &str,
        id: &str,
        revision: Option<u32>,
    ) -> Result<Segment> {
        validation::id(session_id)?;
        validation::id(id)?;
        if revision.is_some_and(|revision| revision == 0 || revision > crate::MAX_REVISION) {
            return Err(DataError::invalid("Revision must be 1–2147483647"));
        }
        let mut query = segment::Entity::find()
            .filter(segment::Column::SessionId.eq(session_id))
            .filter(segment::Column::SegmentId.eq(id));
        query = if let Some(revision) = revision {
            query.filter(segment::Column::Revision.eq(revision as i64))
        } else {
            query.filter(segment::Column::IsCurrent.eq(true))
        };
        let row = query
            .one(&self.db)
            .await?
            .ok_or_else(|| DataError::missing("Segment revision"))?;
        decode(&row.payload)
    }

    pub(crate) async fn list_segments(&self, query: SegmentQuery) -> Result<Page<Segment>> {
        validation::id(&query.session_id)?;
        validation::page(&query.page)?;
        if query.start_us.is_some_and(|v| v < 0)
            || query.end_us.is_some_and(|v| v < 0)
            || matches!((query.start_us,query.end_us),(Some(start),Some(end)) if end <= start)
        {
            return Err(DataError::invalid(
                "Segment range must be non-negative and increasing",
            ));
        }
        let mut select = segment::Entity::find()
            .filter(segment::Column::SessionId.eq(&query.session_id))
            .filter(segment::Column::IsCurrent.eq(true));
        if let Some(track) = query.track_id {
            select = select.filter(segment::Column::TrackId.eq(track));
        }
        if let Some(start) = query.start_us {
            select = select.filter(segment::Column::EndUs.gt(start));
        }
        if let Some(end) = query.end_us {
            select = select.filter(segment::Column::StartUs.lt(end));
        }
        let rows = select
            .order_by_asc(segment::Column::StartUs)
            .order_by_asc(segment::Column::TrackId)
            .order_by_asc(segment::Column::SegmentId)
            .offset(query.page.offset)
            .limit(query.page.limit + 1)
            .all(&self.db)
            .await?;
        Ok(page_of(
            rows.into_iter()
                .map(|row| decode(&row.payload))
                .collect::<Result<_>>()?,
            &query.page,
        ))
    }

    pub(crate) async fn list_artifacts(&self, query: ArtifactQuery) -> Result<Page<Artifact>> {
        validation::text(&query.scope_id, "Scope", 128)?;
        validation::page(&query.page)?;
        if let Some(id) = &query.session_id {
            validation::id(id)?;
        }
        if let Some(kind) = &query.kind {
            validation::text(kind, "Artifact kind", 128)?;
        }
        validation::sources(&query.sources)?;
        if !query.sources.is_empty() {
            return self.latest_source_artifacts(query).await;
        }
        let mut select =
            artifact::Entity::find().filter(artifact::Column::ScopeId.eq(&query.scope_id));
        if let Some(id) = query.session_id {
            select = select.filter(artifact::Column::SessionId.eq(id));
        }
        if let Some(kind) = query.kind {
            select = select.filter(artifact::Column::Kind.eq(kind));
        }
        let rows = select
            .order_by_desc(artifact::Column::Version)
            .order_by_desc(sea_orm::sea_query::Expr::cust("rowid"))
            .offset(query.page.offset)
            .limit(query.page.limit + 1)
            .all(&self.db)
            .await?;
        Ok(page_of(
            rows.into_iter()
                .map(|row| decode(&row.payload))
                .collect::<Result<_>>()?,
            &query.page,
        ))
    }

    async fn latest_source_artifacts(&self, query: ArtifactQuery) -> Result<Page<Artifact>> {
        if query.sources.len() > 100 {
            return Err(DataError::invalid(
                "A source query accepts at most 100 references",
            ));
        }
        let mut conditions = vec!["a.scope_id=?".to_owned(), "s.role='primary'".to_owned()];
        let mut values: Vec<Value> = vec![query.scope_id.clone().into()];
        if let Some(id) = &query.session_id {
            conditions.push("a.session_id=?".into());
            values.push(id.clone().into());
        }
        if let Some(kind) = &query.kind {
            conditions.push("a.kind=?".into());
            values.push(kind.clone().into());
        }
        let mut sources = Vec::new();
        for source in &query.sources {
            sources.push("(s.segment_id=? AND s.revision=?)");
            values.push(source.segment_id.clone().into());
            values.push((source.revision as i64).into());
        }
        conditions.push(format!("({})", sources.join(" OR ")));
        values.push(((query.page.limit + 1) as i64).into());
        values.push((query.page.offset as i64).into());
        let sql = format!(
            "WITH matching AS (SELECT a.id,a.version,a.rowid AS write_sequence,a.payload, ROW_NUMBER() OVER (PARTITION BY s.segment_id,s.revision,a.kind,a.processor_id ORDER BY a.version DESC,a.rowid DESC) AS ordinal FROM artifacts a JOIN artifact_sources s ON s.artifact_id=a.id WHERE {}) SELECT DISTINCT id,version,write_sequence,payload FROM matching WHERE ordinal=1 ORDER BY version DESC,write_sequence DESC LIMIT ? OFFSET ?",
            conditions.join(" AND ")
        );
        let rows = self
            .db
            .query_all_raw(Statement::from_sql_and_values(
                DbBackend::Sqlite,
                sql,
                values,
            ))
            .await?;
        let items = rows
            .into_iter()
            .map(|row| decode(&row.try_get::<String>("", "payload")?))
            .collect::<Result<_>>()?;
        Ok(page_of(items, &query.page))
    }

    pub(crate) async fn get_latest_artifact(
        &self,
        session_id: &str,
        scope_id: &str,
        kind: &str,
    ) -> Result<Option<Artifact>> {
        validation::id(session_id)?;
        validation::text(scope_id, "Scope", 128)?;
        validation::text(kind, "Artifact kind", 128)?;
        artifact::Entity::find()
            .filter(artifact::Column::SessionId.eq(session_id))
            .filter(artifact::Column::ScopeId.eq(scope_id))
            .filter(artifact::Column::Kind.eq(kind))
            .order_by_desc(artifact::Column::Version)
            .order_by_desc(sea_orm::sea_query::Expr::cust("rowid"))
            .one(&self.db)
            .await?
            .map(|row| decode(&row.payload))
            .transpose()
    }

    pub(crate) async fn get_document(
        &self,
        scope_id: &str,
        kind: &str,
        id: &str,
    ) -> Result<Document> {
        validation::text(scope_id, "Scope", 128)?;
        validation::text(kind, "Document kind", 128)?;
        validation::text(id, "Document ID", 256)?;
        let row =
            document::Entity::find_by_id((scope_id.to_owned(), kind.to_owned(), id.to_owned()))
                .one(&self.db)
                .await?
                .ok_or_else(|| DataError::missing("Document"))?;
        decode(&row.payload)
    }

    pub(crate) async fn list_documents(&self, query: DocumentQuery) -> Result<Page<Document>> {
        validation::text(&query.scope_id, "Scope", 128)?;
        validation::page(&query.page)?;
        let mut select =
            document::Entity::find().filter(document::Column::ScopeId.eq(query.scope_id));
        if let Some(kind) = query.kind {
            validation::text(&kind, "Document kind", 128)?;
            select = select.filter(document::Column::Kind.eq(kind));
        }
        if let Some(id) = query.session_id {
            validation::id(&id)?;
            select = select.filter(document::Column::SessionId.eq(id));
        }
        let rows = select
            .order_by_asc(document::Column::Kind)
            .order_by_asc(document::Column::Id)
            .offset(query.page.offset)
            .limit(query.page.limit + 1)
            .all(&self.db)
            .await?;
        Ok(page_of(
            rows.into_iter()
                .map(|row| decode(&row.payload))
                .collect::<Result<_>>()?,
            &query.page,
        ))
    }

    pub(crate) async fn list_changes(&self, after: u64, limit: u64) -> Result<Vec<Change>> {
        validation::page(&PageQuery {
            offset: after,
            limit,
        })?;
        change::Entity::find()
            .filter(change::Column::Sequence.gt(after as i64))
            .order_by_asc(change::Column::Sequence)
            .limit(limit)
            .all(&self.db)
            .await?
            .into_iter()
            .map(|row| {
                Ok(Change {
                    sequence: row.sequence as u64,
                    kind: row.kind,
                    session_id: row.session_id,
                    payload: decode(&row.payload)?,
                })
            })
            .collect()
    }
}

#[async_trait::async_trait]
impl crate::SearchIndex for SqliteRepository {
    async fn search(&self, query: SearchQuery) -> Result<Page<SearchHit>> {
        validation::text(&query.query, "Search query", 2048)?;
        validation::page(&query.page)?;
        if let Some(id) = &query.session_id {
            validation::id(id)?;
        }
        let mut values: Vec<Value> = vec![query.query.into()];
        let condition = if let Some(session_id) = query.session_id {
            values.push(session_id.into());
            " AND s.session_id=?"
        } else {
            ""
        };
        values.push(((query.page.limit + 1) as i64).into());
        values.push((query.page.offset as i64).into());
        let sql = format!(
            "SELECT s.payload AS payload, snippet(segment_search,2,'','',' … ',20) AS snippet, bm25(segment_search) AS rank FROM segment_search JOIN segments s ON s.segment_id=segment_search.segment_id AND s.is_current=1 WHERE segment_search MATCH ?{condition} ORDER BY rank,s.start_us,s.track_id,s.segment_id LIMIT ? OFFSET ?"
        );
        let rows = self
            .db
            .query_all_raw(Statement::from_sql_and_values(
                DbBackend::Sqlite,
                sql,
                values,
            ))
            .await
            .map_err(|_| DataError::invalid("Search query is not valid FTS5 syntax"))?;
        let hits = rows
            .into_iter()
            .map(|row| {
                Ok(SearchHit {
                    segment: decode(&row.try_get::<String>("", "payload")?)?,
                    snippet: row.try_get("", "snippet")?,
                    rank: row.try_get("", "rank")?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(page_of(hits, &query.page))
    }
}
