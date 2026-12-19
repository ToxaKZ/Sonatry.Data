//! Embeddable storage contracts and SQLite implementation for Sonatry.

mod audio_store;
mod entities;
mod error;
mod ffi;
mod limits;
pub mod models;
mod repository;
mod search_index;
mod sqlite;
mod validation;

pub use audio_store::AudioStore;
pub use error::{DataError, Result};
pub use limits::{MAX_REVISION, MAX_SAFE_INTEGER};
pub use repository::DataRepository;
pub use search_index::SearchIndex;
pub use sqlite::SqliteRepository;
