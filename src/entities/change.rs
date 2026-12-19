pub use super::relation::Relation;
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "changes")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub sequence: i64,
    pub kind: String,
    pub session_id: Option<String>,
    pub payload: String,
}

impl ActiveModelBehavior for ActiveModel {}
