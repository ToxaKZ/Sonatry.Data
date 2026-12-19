pub use super::relation::Relation;
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "segments")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub segment_id: String,
    #[sea_orm(primary_key, auto_increment = false)]
    pub revision: i64,
    pub session_id: String,
    pub track_id: String,
    pub start_us: i64,
    pub end_us: i64,
    pub is_current: bool,
    pub payload: String,
}

impl ActiveModelBehavior for ActiveModel {}
