mod audio;
mod batches;
mod mutations;
mod queries;
mod recovery_report;
mod repository_impl;

use crate::{DataError, Result, entities, validation};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DbBackend, Statement,
};
use std::{
    collections::{HashMap, HashSet},
    fs::{File, OpenOptions},
    path::{Component, Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tokio::sync::Mutex as AsyncMutex;

pub use recovery_report::RecoveryReport;

pub struct SqliteRepository {
    pub(crate) db: DatabaseConnection,
    pub(crate) audio_root: PathBuf,
    pub(crate) writer: AsyncMutex<()>,
    corrupt_audio_tracks: Mutex<HashMap<String, HashSet<String>>>,
    owner_lock: Mutex<Option<File>>,
    pub recovery: RecoveryReport,
}

pub(crate) fn decode<T: serde::de::DeserializeOwned>(payload: &str) -> Result<T> {
    serde_json::from_str(payload)
        .map_err(|_| DataError::new("storage_corrupt", "Stored data does not match its schema"))
}

pub(crate) fn page_of<T>(
    mut items: Vec<T>,
    page: &crate::models::PageQuery,
) -> crate::models::Page<T> {
    let next_offset = (items.len() as u64 > page.limit).then(|| page.offset + page.limit);
    items.truncate(page.limit as usize);
    crate::models::Page { items, next_offset }
}

impl SqliteRepository {
    pub async fn open(path: &Path, audio_directory: Option<&Path>) -> Result<Self> {
        if path.as_os_str().is_empty() || path.file_name().is_none() {
            return Err(DataError::invalid("A database file path is required"));
        }
        let mut path = std::path::absolute(path)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        path = if path.exists() {
            path.canonicalize()?
        } else {
            path.parent()
                .ok_or_else(|| DataError::invalid("A database parent directory is required"))?
                .canonicalize()?
                .join(
                    path.file_name()
                        .ok_or_else(|| DataError::invalid("A database file name is required"))?,
                )
        };
        Self::check_existing_schema(&path).await?;
        let mut lock_path = path.as_os_str().to_os_string();
        lock_path.push(".owner.lock");
        let owner = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(PathBuf::from(lock_path))?;
        owner.try_lock().map_err(|_| {
            DataError::new("store_in_use", "This database already has an active owner")
        })?;
        let db = Self::connect(&path, false).await?;
        let version = db
            .query_one_raw(Statement::from_string(
                DbBackend::Sqlite,
                "PRAGMA user_version",
            ))
            .await?
            .ok_or_else(|| {
                DataError::new(
                    "incompatible_schema",
                    "Database schema version was not readable",
                )
            })?
            .try_get::<i64>("", "user_version")?;
        if version > 1 {
            return Err(DataError::new(
                "incompatible_schema",
                "This database requires a newer Sonatry.Data",
            ));
        }
        if version == 0 {
            use sea_orm::TransactionTrait;
            let txn = db.begin().await?;
            txn.execute_unprepared(include_str!("schema.sql")).await?;
            let owner_id = uuid::Uuid::new_v4().to_string();
            txn.execute_raw(Statement::from_sql_and_values(DbBackend::Sqlite,
                "INSERT INTO store_metadata(key,value) VALUES ('owner_id',?),('schema','sonatry-data-1')", [owner_id.into()])).await?;
            txn.execute_unprepared("PRAGMA user_version = 1").await?;
            txn.commit().await?;
        }
        let owner_id = db
            .query_one_raw(Statement::from_string(
                DbBackend::Sqlite,
                "SELECT value FROM store_metadata WHERE key = 'owner_id'",
            ))
            .await?
            .ok_or_else(|| {
                DataError::new("incompatible_schema", "Database owner metadata is missing")
            })?
            .try_get::<String>("", "value")?;
        validation::id(&owner_id)?;
        let base_audio = audio_directory
            .map(Path::to_path_buf)
            .unwrap_or_else(|| path.with_extension("audio"));
        let audio_root = std::path::absolute(base_audio)?.join(owner_id);
        std::fs::create_dir_all(&audio_root)?;
        let audio_root = audio_root.canonicalize()?;
        let mut store = Self {
            db,
            audio_root,
            writer: AsyncMutex::new(()),
            corrupt_audio_tracks: Mutex::new(HashMap::new()),
            owner_lock: Mutex::new(Some(owner)),
            recovery: RecoveryReport::default(),
        };
        store.recovery = store.recover_audio().await?;
        Ok(store)
    }

    async fn connect(path: &Path, read_only: bool) -> Result<DatabaseConnection> {
        let path = path.to_path_buf();
        let mut options = ConnectOptions::new("sqlite://sonatry.db");
        options
            .max_connections(if read_only { 1 } else { 4 })
            .min_connections(1)
            .sqlx_logging(false);
        options.map_sqlx_sqlite_opts(move |opts| {
            let opts = opts
                .filename(&path)
                .create_if_missing(!read_only)
                .read_only(read_only)
                .foreign_keys(true)
                .busy_timeout(Duration::from_secs(10));
            if read_only {
                opts
            } else {
                opts.pragma("journal_mode", "WAL")
                    .pragma("synchronous", "FULL")
            }
        });
        Ok(Database::connect(options).await?)
    }

    async fn check_existing_schema(path: &Path) -> Result<()> {
        if !path.exists() || path.metadata()?.len() == 0 {
            return Ok(());
        }
        let db = Self::connect(path, true).await?;
        let tables = db
            .query_all_raw(Statement::from_string(
                DbBackend::Sqlite,
                "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            ))
            .await?;
        let names = tables
            .iter()
            .map(|r| r.try_get::<String>("", "name"))
            .collect::<std::result::Result<HashSet<_>, _>>()?;
        let version = db
            .query_one_raw(Statement::from_string(
                DbBackend::Sqlite,
                "PRAGMA user_version",
            ))
            .await?
            .ok_or_else(|| {
                DataError::new(
                    "incompatible_schema",
                    "Database schema version was not readable",
                )
            })?
            .try_get::<i64>("", "user_version")?;
        let compatible = if names.is_empty() {
            version == 0
        } else if version == 1 && names.contains("store_metadata") {
            db.query_one_raw(Statement::from_string(
                DbBackend::Sqlite,
                "SELECT value FROM store_metadata WHERE key = 'schema' AND value='sonatry-data-1'",
            ))
            .await?
            .is_some()
        } else {
            false
        };
        db.close().await?;
        if !compatible {
            return Err(DataError::new(
                "incompatible_schema",
                "This file is not a Sonatry.Data database; import the old archive into a separate database",
            ));
        }
        Ok(())
    }

    pub async fn close(&self) -> Result<()> {
        let _write = self.writer.lock().await;
        self.db.clone().close().await?;
        self.owner_lock
            .lock()
            .map_err(|_| DataError::new("storage_error", "Owner lock is unavailable"))?
            .take();
        Ok(())
    }

    pub(crate) fn chunk_path(&self, relative: &str) -> Result<PathBuf> {
        let path = Path::new(relative);
        if path.components().count() != 1
            || !matches!(path.components().next(), Some(Component::Normal(_)))
        {
            return Err(DataError::new(
                "audio_corrupt",
                "Audio chunk path is invalid",
            ));
        }
        let full = self.audio_root.join(path);
        if full
            .symlink_metadata()
            .is_ok_and(|metadata| metadata.file_type().is_symlink())
        {
            return Err(DataError::new(
                "audio_corrupt",
                "Audio chunks cannot be symbolic links",
            ));
        }
        Ok(full)
    }

    async fn recover_audio(&mut self) -> Result<RecoveryReport> {
        use entities::audio_chunk::{Column, Entity};
        use sea_orm::{EntityTrait, QueryOrder};
        let chunks = Entity::find()
            .order_by_asc(Column::SessionId)
            .order_by_asc(Column::TrackId)
            .order_by_asc(Column::StartFrame)
            .all(&self.db)
            .await?;
        let known: HashSet<_> = chunks.iter().map(|c| c.relative_path.as_str()).collect();
        let mut report = RecoveryReport::default();
        let mut track = None;
        let mut end = Some(0);
        for chunk in &chunks {
            let key = (&chunk.session_id, &chunk.track_id);
            if track != Some(key) {
                track = Some(key);
                end = Some(0);
            }
            let next = chunk.start_frame.checked_add(chunk.frame_count);
            if end != Some(chunk.start_frame) || next.is_none() {
                self.corrupt_audio_tracks
                    .get_mut()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .entry(chunk.session_id.clone())
                    .or_default()
                    .insert(chunk.track_id.clone());
            }
            end = next;
            if self
                .chunk_path(&chunk.relative_path)
                .ok()
                .and_then(|path| path.metadata().ok())
                .map(|m| m.len())
                != Some(chunk.byte_length as u64)
            {
                report.unavailable_chunks += 1;
            }
        }
        for entry in std::fs::read_dir(&self.audio_root)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let file = entry.file_name().to_string_lossy().to_string();
            let stem = file
                .strip_suffix(".pcm")
                .or_else(|| file.strip_suffix(".partial"));
            if stem.is_some_and(|stem| uuid::Uuid::parse_str(stem).is_ok())
                && !known.contains(file.as_str())
            {
                std::fs::remove_file(entry.path())?;
                report.removed_orphan_files += 1;
            }
        }
        Ok(report)
    }
}
