use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::BigDecimal;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Item {
    pub id: i32,
    pub name: String,
    pub source_id: i32,
    /// Slug of the source row ("XPHB", "PHB", ...) — joined from `sources`.
    pub source_slug: String,
    /// Human-readable source name (`sources.full_name`).
    pub source_name: String,
    pub r#type: Option<String>, // "type" is a reserved keyword
    pub rarity: Option<String>,
    #[schema(value_type = Option<f64>)]
    pub weight: Option<BigDecimal>,
    pub value_cp: Option<i32>,
    pub damage: Option<Value>, // JSONB
    pub armor_class: Option<i32>,
    pub properties: Vec<String>,
    pub mastery: Vec<String>,
    pub requires_attune: bool,
    pub entries: Option<Value>, // JSONB
    pub is_magic: bool,
}
