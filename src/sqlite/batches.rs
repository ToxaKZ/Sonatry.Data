use super::{SqliteRepository, decode};
use crate::{
    DataError, Result,
    entities::{artifact, artifact_source, document, segment, track},
    models::*,
    validation,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, ConnectionTrait, DbBackend, EntityTrait,
    QueryFilter, QueryOrder, Statement, TransactionTrait,
};

impl SqliteRepository {
    pub(crate) async fn commit_batch(&self, batch: WriteBatch, importing: bool) -> Result<()> {
        if batch.segments.len() + batch.artifacts.len() + batch.documents.len() > 500 {
            return Err(DataError::invalid("A batch can contain at most 500 writes"));
        }
        if batch
            .segments
            .iter()
            .any(|write| write.expected_revision > crate::MAX_REVISION)
            || batch
                .documents
                .iter()
                .any(|write| write.expected_revision > crate::MAX_REVISION)
            || batch.artifacts.iter().any(|write| {
                write
                    .expected_version
                    .is_some_and(|version| version > crate::MAX_REVISION)
            })
        {
            return Err(DataError::invalid(
                "Expected revision/version exceeds 2147483647",
            ));
        }
        let _writer = self.writer.lock().await;
        let transaction = self.db.begin().await?;
        for write in batch.segments {
            Self::write_segment(&transaction, write, importing).await?;
        }
        for write in batch.artifacts {
            Self::write_artifact(&transaction, write).await?;
        }
        for write in batch.documents {
            Self::write_document(&transaction, write, importing).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    async fn write_segment<C: ConnectionTrait>(
        connection: &C,
        write: SegmentWrite,
        importing: bool,
    ) -> Result<()> {
        let value = write.segment;
        validation::segment(&value)?;
        if let Some(existing) =
            segment::Entity::find_by_id((value.segment_id.clone(), value.revision as i64))
                .one(connection)
                .await?
        {
            if importing {
                return Err(DataError::conflict());
            }
            if decode::<Segment>(&existing.payload)? == value {
                return Ok(());
            }
            return Err(DataError::conflict());
        }
        let previous = segment::Entity::find()
            .filter(segment::Column::SegmentId.eq(&value.segment_id))
            .filter(segment::Column::IsCurrent.eq(true))
            .one(connection)
            .await?;
        let revision = previous.as_ref().map_or(0, |row| row.revision as u32);
        if write.expected_revision != revision
            || (importing && revision != 0)
            || (!importing
                && value.revision != revision.checked_add(1).ok_or_else(DataError::conflict)?)
        {
            return Err(DataError::conflict());
        }
        if previous
            .as_ref()
            .is_some_and(|row| row.session_id != value.session_id || row.track_id != value.track_id)
        {
            return Err(DataError::invalid(
                "A segment cannot change its session or track",
            ));
        }
        if track::Entity::find_by_id((value.session_id.clone(), value.track_id.clone()))
            .one(connection)
            .await?
            .is_none()
        {
            return Err(DataError::missing("Track"));
        }
        if previous.is_some() {
            let result = segment::Entity::update_many()
                .col_expr(
                    segment::Column::IsCurrent,
                    sea_orm::sea_query::Expr::value(false),
                )
                .filter(segment::Column::SegmentId.eq(&value.segment_id))
                .filter(segment::Column::Revision.eq(revision as i64))
                .filter(segment::Column::IsCurrent.eq(true))
                .exec(connection)
                .await?;
            if result.rows_affected != 1 {
                return Err(DataError::conflict());
            }
        }
        segment::ActiveModel {
            segment_id: Set(value.segment_id.clone()),
            revision: Set(value.revision as i64),
            session_id: Set(value.session_id.clone()),
            track_id: Set(value.track_id.clone()),
            start_us: Set(value.start_us),
            end_us: Set(value.end_us),
            is_current: Set(true),
            payload: Set(serde_json::to_string(&value)?),
        }
        .insert(connection)
        .await?;
        connection
            .execute_raw(Statement::from_sql_and_values(
                DbBackend::Sqlite,
                "DELETE FROM segment_search WHERE segment_id=?",
                [value.segment_id.clone().into()],
            ))
            .await?;
        connection
            .execute_raw(Statement::from_sql_and_values(
                DbBackend::Sqlite,
                "INSERT INTO segment_search(segment_id,session_id,text) VALUES (?,?,?)",
                [
                    value.segment_id.clone().into(),
                    value.session_id.clone().into(),
                    value.text.clone().into(),
                ],
            ))
            .await?;
        Self::record_change(
            connection,
            "segment.saved",
            Some(&value.session_id),
            serde_json::json!({"segmentId":value.segment_id,"revision":value.revision}),
        )
        .await?;
        Ok(())
    }

    async fn write_artifact<C: ConnectionTrait>(
        connection: &C,
        write: ArtifactWrite,
    ) -> Result<()> {
        let mut value = write.artifact;
        let existing = artifact::Entity::find_by_id(value.id.clone())
            .one(connection)
            .await?;
        if value.created_at.is_empty() {
            value.created_at = existing
                .as_ref()
                .map(|row| row.created_at.clone())
                .unwrap_or_else(crate::models::now);
        }
        value.created_at = crate::models::timestamp(&value.created_at)?;
        validation::artifact(&value)?;
        if let Some(existing) = existing {
            if decode::<Artifact>(&existing.payload)? == value {
                return Ok(());
            }
            return Err(DataError::conflict());
        }
        if let Some(expected) = write.expected_version {
            let latest = artifact::Entity::find()
                .filter(artifact::Column::SessionId.eq(&value.session_id))
                .filter(artifact::Column::ScopeId.eq(&value.scope_id))
                .filter(artifact::Column::Kind.eq(&value.kind))
                .order_by_desc(artifact::Column::Version)
                .order_by_desc(artifact::Column::CreatedAt)
                .one(connection)
                .await?;
            if latest.map_or(0, |row| row.version as u32) != expected
                || value.version != expected.checked_add(1).ok_or_else(DataError::conflict)?
            {
                return Err(DataError::conflict());
            }
        }
        for source in &value.sources {
            let stored =
                segment::Entity::find_by_id((source.segment_id.clone(), source.revision as i64))
                    .one(connection)
                    .await?;
            if stored
                .as_ref()
                .is_none_or(|segment| segment.session_id != value.session_id)
            {
                return Err(DataError::new(
                    "invalid_source",
                    "Every artifact source must identify an existing revision in the same session",
                ));
            }
        }
        artifact::ActiveModel {
            id: Set(value.id.clone()),
            session_id: Set(value.session_id.clone()),
            scope_id: Set(value.scope_id.clone()),
            kind: Set(value.kind.clone()),
            version: Set(value.version as i64),
            processor_id: Set(value.processor_id.clone()),
            created_at: Set(value.created_at.clone()),
            payload: Set(serde_json::to_string(&value)?),
        }
        .insert(connection)
        .await?;
        for source in &value.sources {
            artifact_source::ActiveModel {
                artifact_id: Set(value.id.clone()),
                segment_id: Set(source.segment_id.clone()),
                revision: Set(source.revision as i64),
                role: Set(source.role.clone()),
            }
            .insert(connection)
            .await?;
        }
        Self::record_change(connection, "artifact.saved", Some(&value.session_id), serde_json::json!({"artifactId":value.id,"scopeId":value.scope_id,"kind":value.kind,"version":value.version})).await?;
        Ok(())
    }

    async fn write_document<C: ConnectionTrait>(
        connection: &C,
        write: DocumentWrite,
        importing: bool,
    ) -> Result<()> {
        let value = write.document;
        validation::document(&value)?;
        let existing = document::Entity::find_by_id((
            value.scope_id.clone(),
            value.kind.clone(),
            value.id.clone(),
        ))
        .one(connection)
        .await?;
        if let Some(existing) = &existing {
            if importing {
                return Err(DataError::conflict());
            }
            if decode::<Document>(&existing.payload)? == value {
                return Ok(());
            }
            if existing.session_id != value.session_id {
                return Err(DataError::invalid("A document cannot change its session"));
            }
        }
        let revision = existing.as_ref().map_or(0, |row| row.revision as u32);
        if write.expected_revision != revision
            || (!importing
                && value.revision != revision.checked_add(1).ok_or_else(DataError::conflict)?)
        {
            return Err(DataError::conflict());
        }
        let model = document::ActiveModel {
            scope_id: Set(value.scope_id.clone()),
            kind: Set(value.kind.clone()),
            id: Set(value.id.clone()),
            session_id: Set(value.session_id.clone()),
            revision: Set(value.revision as i64),
            payload: Set(serde_json::to_string(&value)?),
        };
        if existing.is_some() {
            model.update(connection).await?;
        } else {
            model.insert(connection).await?;
        }
        Self::record_change(connection, "document.saved", value.session_id.as_deref(), serde_json::json!({"id":value.id,"kind":value.kind,"scopeId":value.scope_id,"revision":value.revision})).await?;
        Ok(())
    }
}
