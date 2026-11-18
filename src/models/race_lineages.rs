use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct RaceLineage {
    pub id: i32,
    pub race_id: i32,
    pub source_id: i32,
    pub lineage_name: String,
    pub lineage_type: String,
    pub description: Option<String>,
    pub level_1_benefit: Option<String>,
    pub level_3_benefit: Option<String>,
    pub level_5_benefit: Option<String>,
    pub spell_data: Option<Value>,
    pub ability_data: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CharacterRaceLineage {
    pub id: i32,
    pub character_id: Uuid,
    pub race_lineage_id: i32,
    pub spellcasting_ability: Option<String>,
    pub selected_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CharacterRaceLineageResponse {
    pub id: i32,
    pub character_id: Uuid,
    pub race_lineage_id: i32,
    pub lineage_name: String,
    pub lineage_type: String,
    pub spellcasting_ability: Option<String>,
    pub level_1_benefit: Option<String>,
    pub level_3_benefit: Option<String>,
    pub level_5_benefit: Option<String>,
    pub spell_data: Option<Value>,
    pub ability_data: Option<Value>,
    pub selected_at: chrono::DateTime<chrono::Utc>,
}
