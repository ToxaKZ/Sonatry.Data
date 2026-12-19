pub use super::relation::Relation;
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "audio_chunks")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub session_id: String,
    pub track_id: String,
    pub start_frame: i64,
    pub frame_count: i64,
    pub byte_length: i64,
    pub relative_path: String,
}

impl ActiveModelBehavior for ActiveModel {}
