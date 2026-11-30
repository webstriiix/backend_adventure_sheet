use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Background {
    pub id: i32,
    pub name: String,
    pub source_id: i32,
    /// Slug of the source row ("XPHB", "PHB", ...) — joined from `sources`.
    pub source_slug: String,
    /// Human-readable source name (`sources.full_name`).
    pub source_name: String,
    pub skill_proficiencies: Option<Value>,
    pub tool_proficiencies: Option<Value>,
    pub language_count: Option<i32>,
    pub starting_equipment: Option<Value>,
    pub ability_bonuses: Option<Value>,
    pub grants_bonus_feat: Option<bool>,
    pub granted_feat_id: Option<i32>,
    pub entries: Value,
    pub image_url: Option<String>,
    pub fluff_text: Option<String>,
    pub language_proficiencies: Option<Value>,
}
