use serde::{Deserialize, Serialize};
use serde_json::Value;

/// class row from the DB
#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Class {
    pub id: i32,
    pub name: String,
    pub source_slug: String,
    /// Human-readable source name (`sources.full_name`).
    pub source_name: String,
    pub hit_die: i32,
    pub proficiency_saves: Vec<String>,
    pub spellcasting_ability: Option<String>,
    pub caster_progression: Option<String>,
    pub weapon_proficiencies: Vec<String>,
    pub armor_proficiencies: Vec<String>,
    pub skill_choices: Value, // JSONB
    pub starting_equipment: Value,
    pub multiclass_requirements: Option<Value>,
    pub class_table: Value,               // JSONB — level/slot progression
    pub spell_slots: Option<Value>, // JSONB — rowsSpellProgression extracted from classTableGroups
    pub additional_spells: Option<Value>, // JSONB — always-prepared/known spells from class features
    pub subclass_title: String,
    pub edition: Option<String>,
    pub asi_levels: Option<Vec<i32>>,
    pub tool_proficiencies: Option<Value>,
}

/// One row of class_feature table
#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ClassFeature {
    pub id: i32,
    pub name: String,
    pub source_slug: String,
    pub class_name: String,
    pub level: i32,
    pub entries: Value,
    pub is_subclass_gate: bool, // true = "pick subclass at this level"
}

/// subclass table
#[derive(Debug, Serialize, Deserialize, Clone, sqlx::FromRow, utoipa::ToSchema)]
pub struct Subclass {
    pub id: i32,
    pub name: String,
    pub short_name: String,
    pub source_slug: String,
    pub class_name: String,
    pub class_source: String,
    pub unlock_level: i32,
    pub fluff_text: Option<String>,
    pub fluff_image_url: Option<String>,
    pub additional_spells: Option<Value>, // JSONB — subclass-specific always-prepared/known spells
}

/// Feature belonging to specific class
#[derive(Debug, Serialize, Deserialize, Clone, sqlx::FromRow, utoipa::ToSchema)]
pub struct SubclassFeature {
    pub id: i32,
    pub name: String,
    pub source_slug: String,
    pub subclass_short_name: String,
    pub subclass_source: String,
    pub class_name: String,
    pub level: i32,
    pub header: Option<i32>, // display indent level
    pub entries: Value,
}

/// Class detail view for frontend
#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ClassDetail {
    pub class: Class,
    pub features: Vec<ClassFeature>, // sorted by level
    pub subclasses: Vec<SubclassWithFeatures>,
}

#[derive(Debug, Serialize, Deserialize, Clone, utoipa::ToSchema)]
pub struct SubclassWithFeatures {
    pub subclass: Subclass,
    pub features: Vec<SubclassFeature>, // sorted by level
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ClassResources {
    pub class_name: String,
    pub source: String,
    pub level: i32,
    pub channel_divinity_uses: Option<i64>,
    pub lay_on_hands_pool: i64,
    pub subclass_options: Vec<SubclassOption>,
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SubclassOption {
    pub subclass_feature_id: i32,
    pub name: String,
    pub level: i32,
    pub subclass_short_name: String,
    pub subclass_source: String,
    pub entries: Value,
}
