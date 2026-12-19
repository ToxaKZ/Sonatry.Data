use std::fmt::{Display, Formatter};

#[derive(Debug, Clone)]
pub struct DataError {
    pub code: &'static str,
    pub message: String,
}

impl DataError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid_input", message)
    }

    pub fn missing(entity: &str) -> Self {
        Self::new("not_found", format!("{entity} was not found"))
    }

    pub fn conflict() -> Self {
        Self::new(
            "revision_conflict",
            "The stored value changed; read its current revision before retrying",
        )
    }
}

impl Display for DataError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for DataError {}

impl From<sea_orm::DbErr> for DataError {
    fn from(_: sea_orm::DbErr) -> Self {
        Self::new("storage_error", "The database operation failed")
    }
}

impl From<std::io::Error> for DataError {
    fn from(_: std::io::Error) -> Self {
        Self::new("audio_io_error", "The audio file operation failed")
    }
}

impl From<serde_json::Error> for DataError {
    fn from(_: serde_json::Error) -> Self {
        Self::invalid("The request or stored payload does not match its schema")
    }
}

pub type Result<T> = std::result::Result<T, DataError>;
