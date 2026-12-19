pub use super::relation::Relation;
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "artifacts")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub session_id: String,
    pub scope_id: String,
    pub kind: String,
    pub version: i64,
    pub processor_id: String,
    pub created_at: String,
    pub payload: String,
}

impl ActiveModelBehavior for ActiveModel {}
