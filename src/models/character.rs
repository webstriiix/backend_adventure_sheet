use crate::rules::HitDieEntry;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

impl Character {
    /// Clamp current_hp so it never exceeds max_hp.
    pub fn clamp_hp(&mut self) {
        self.current_hp = self.current_hp.min(self.max_hp);
    }

    /// Returns an error if any currency field is negative.
    pub fn validate_currency(&self) -> std::result::Result<(), String> {
        if self.cp < 0 {
            return Err("cp cannot be negative".into());
        }
        if self.sp < 0 {
            return Err("sp cannot be negative".into());
        }
        if self.ep < 0 {
            return Err("ep cannot be negative".into());
        }
        if self.gp < 0 {
            return Err("gp cannot be negative".into());
        }
        if self.pp < 0 {
            return Err("pp cannot be negative".into());
        }
        Ok(())
    }
}

impl AsiChoiceRequest {
    /// Validate ASI bumps against D&D 5e rules:
    /// - No single stat may be increased by more than 2.
    /// - If a feat is selected, no stat bumps are allowed.
    /// - Otherwise, you may increase one ability by 2 OR two abilities by 1 each.
    pub fn validate(&self) -> std::result::Result<(), String> {
        let bumps = [
            ("str", self.bump_str),
            ("dex", self.bump_dex),
            ("con", self.bump_con),
            ("int", self.bump_int),
            ("wis", self.bump_wis),
            ("cha", self.bump_cha),
        ];

        for (name, val) in &bumps {
            match val {
                Some(v) if *v > 2 => {
                    return Err(format!("Cannot increase {} by more than 2", name));
                }
                Some(v) if *v < 0 => {
                    return Err(format!("Cannot decrease {}", name));
                }
                _ => {}
            }
        }

        let total_bump: i32 = bumps.iter().map(|(_, v)| v.unwrap_or(0)).sum();
        let bumped_count = bumps.iter().filter(|(_, v)| v.unwrap_or(0) > 0).count();

        if self.feat_id.is_some() {
            if total_bump > 0 {
                return Err("Cannot increase ability scores when selecting a feat".into());
            }
            return Ok(());
        }

        match bumped_count {
            0 => {
                return Err("Must increase at least one ability score or select a feat".into());
            }
            1 => {
                if total_bump > 2 {
                    return Err("A single ability score can only be increased by up to 2".into());
                }
            }
            2 => {
                if total_bump > 2 {
                    return Err(
                        "When increasing two abilities, total increase cannot exceed 2".into(),
                    );
                }
            }
            _ => {
                return Err("Can only increase up to 2 ability scores".into());
            }
        }

        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Character {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub experience_pts: i32,
    pub race_id: Option<i32>,
    pub subrace_id: Option<i32>,
    pub background_id: Option<i32>,
    pub class_id: Option<i32>,
    pub str: i32,
    pub dex: i32,
    pub con: i32,
    pub int: i32,
    pub wis: i32,
    pub cha: i32,
    pub max_hp: i32,
    pub current_hp: i32,
    pub temp_hp: i32,
    pub inspiration: bool,
    pub notes: Option<String>,
    pub death_saves_successes: i32,
    pub death_saves_failures: i32,
    pub cp: i32,
    pub sp: i32,
    pub ep: i32,
    pub gp: i32,
    pub pp: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub languages: Option<Vec<String>>,
    /// `null` when the character has the size of its species.
    pub size: Option<String>,
}

/// Creature sizes, from small to large.
pub const SIZES: [&str; 6] = ["Tiny", "Small", "Medium", "Large", "Huge", "Gargantuan"];

/// The stored spelling of a size, e.g. "Medium" for "medium".
pub fn parse_size(size: &str) -> std::result::Result<&'static str, String> {
    SIZES
        .into_iter()
        .find(|s| s.eq_ignore_ascii_case(size.trim()))
        .ok_or_else(|| format!("size must be one of: {}", SIZES.join(", ")))
}

/// Standard conditions a character can have.
pub const CONDITIONS: [&str; 15] = [
    "Blinded",
    "Charmed",
    "Deafened",
    "Exhaustion",
    "Frightened",
    "Grappled",
    "Incapacitated",
    "Invisible",
    "Paralyzed",
    "Petrified",
    "Poisoned",
    "Prone",
    "Restrained",
    "Stunned",
    "Unconscious",
];

/// The stored spelling of a condition, e.g. "Poisoned" for " poisoned ".
pub fn parse_condition(condition: &str) -> std::result::Result<&'static str, String> {
    CONDITIONS
        .into_iter()
        .find(|c| c.eq_ignore_ascii_case(condition.trim()))
        .ok_or_else(|| format!("unknown condition: {condition}"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CharacterConditions {
    pub conditions: Vec<String>,
    pub exhaustion: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UpdateCharacterConditions {
    pub conditions: Vec<String>,
    pub exhaustion: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CharacterConcentration {
    pub spell_id: Option<i32>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CharacterSpellSlot {
    pub character_id: Uuid,
    pub slot_level: i32,
    pub expended: i32,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CharacterHitDice {
    pub character_id: Uuid,
    pub die_size: i32,
    pub expended: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CharacterHitDiceResponse {
    pub con_modifier: i32,
    pub dice: Vec<HitDieEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AbilityScoreInfo {
    pub score: i32,
    pub modifier: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CharacterAbilitiesSheet {
    pub str: AbilityScoreInfo,
    pub dex: AbilityScoreInfo,
    pub con: AbilityScoreInfo,
    pub int: AbilityScoreInfo,
    pub wis: AbilityScoreInfo,
    pub cha: AbilityScoreInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ArmorClassSheet {
    pub value: i32,
    pub source: String,
    pub armor: Option<String>,
    pub shield: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DeathSavesCount {
    pub successes: i32,
    pub failures: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct HitPointsSheet {
    pub max: i32,
    pub current: i32,
    pub temp: i32,
    pub status: String,
    pub death_saves: DeathSavesCount,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SavingThrowSheet {
    pub ability: String,
    pub modifier: i32,
    pub proficient: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SkillSheet {
    pub skill: String,
    pub ability: String,
    pub modifier: i32,
    pub proficient: bool,
    pub expertise: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SpellcastingSheet {
    pub class_id: i32,
    pub class_name: String,
    pub ability: String,
    pub save_dc: i32,
    pub attack_bonus: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CharacterSheetResponse {
    pub character_id: Uuid,
    pub name: String,
    pub total_level: i32,
    pub proficiency_bonus: i32,
    pub abilities: CharacterAbilitiesSheet,
    pub initiative: i32,
    pub armor_class: ArmorClassSheet,
    pub hit_points: HitPointsSheet,
    pub saving_throws: Vec<SavingThrowSheet>,
    pub skills: Vec<SkillSheet>,
    pub passive_perception: i32,
    pub spellcasting: Vec<SpellcastingSheet>,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ApplyDamageRequest {
    pub amount: i32,
    #[serde(default)]
    pub critical: bool,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ApplyHealRequest {
    pub amount: i32,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ApplyTempHpRequest {
    pub amount: i32,
    #[serde(default)]
    pub replace: bool,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct RollDeathSaveRequest {
    pub roll: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DamageResultInfo {
    pub absorbed_by_temp_hp: i32,
    pub hp_lost: i32,
    pub instant_death: bool,
    pub death_save_failures_added: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct HealResultInfo {
    pub healed: i32,
    pub revived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TempHpResultInfo {
    pub previous: i32,
    pub current: i32,
    pub replaced: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DeathSaveResultInfo {
    pub roll: i32,
    pub outcome: crate::rules::DeathSaveOutcome,
    pub became_stable: bool,
    pub died: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DamageResponse {
    pub character: Character,
    pub status: crate::rules::LifeStatus,
    pub death_saves: DeathSavesCount,
    pub result: DamageResultInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct HealResponse {
    pub character: Character,
    pub status: crate::rules::LifeStatus,
    pub death_saves: DeathSavesCount,
    pub result: HealResultInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TempHpResponse {
    pub character: Character,
    pub status: crate::rules::LifeStatus,
    pub death_saves: DeathSavesCount,
    pub result: TempHpResultInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DeathSaveResponse {
    pub character: Character,
    pub status: crate::rules::LifeStatus,
    pub death_saves: DeathSavesCount,
    pub result: DeathSaveResultInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CreateCharacterSkill {
    pub skill: String,
    pub level: Option<String>,
    pub source: Option<String>,
    /// Grant key of the feature choice that produced this skill (optional).
    #[serde(default)]
    pub grant_key: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct CreateCharacter {
    pub name: String,
    pub class_id: i32,
    pub race_id: Option<i32>,
    pub subrace_id: Option<i32>,
    pub background_id: Option<i32>,
    pub str: i32,
    pub dex: i32,
    pub con: i32,
    pub int: i32,
    pub wis: i32,
    pub cha: i32,
    #[deprecated(
        note = "Ignored by server; max_hp is calculated from class hit die and CON modifier"
    )]
    pub max_hp: Option<i32>,
    pub bonus_feat_id: Option<i32>,
    pub background_feat_id: Option<i32>,
    pub languages: Option<Vec<String>>,
    pub skills: Option<Vec<CreateCharacterSkill>>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub cp: Option<i32>,
    #[serde(default)]
    pub sp: Option<i32>,
    #[serde(default)]
    pub ep: Option<i32>,
    #[serde(default)]
    pub gp: Option<i32>,
    #[serde(default)]
    pub pp: Option<i32>,
    /// `Tiny` to `Gargantuan`. Left out: the size of the species.
    #[serde(default)]
    pub size: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateCharacter {
    pub name: String,
    pub class_id: Option<i32>,
    pub subclass_id: Option<i32>,
    pub experience_pts: i32,
    pub race_id: Option<i32>,
    pub subrace_id: Option<i32>,
    pub background_id: Option<i32>,
    pub str: i32,
    pub dex: i32,
    pub con: i32,
    pub int: i32,
    pub wis: i32,
    pub cha: i32,
    pub max_hp: i32,
    pub current_hp: i32,
    pub temp_hp: i32,
    pub inspiration: Option<bool>,
    pub notes: Option<String>,
    pub death_saves_successes: Option<i32>,
    pub death_saves_failures: Option<i32>,
    pub cp: Option<i32>,
    pub sp: Option<i32>,
    pub ep: Option<i32>,
    pub gp: Option<i32>,
    pub pp: Option<i32>,
    pub languages: Option<Vec<String>>,
    /// `null` keeps the size, an empty string goes back to that of the species.
    #[serde(default)]
    pub size: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateSpellSlot {
    pub expended: i32,
}

/// Which spell slot table applies to a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpellSlotTableKind {
    /// The character has no regular spellcasting class.
    None,
    /// A single spellcasting class: its own class table applies.
    Class,
    /// Two or more spellcasting classes: the combined Multiclass Spellcaster
    /// table applies.
    Multiclass,
}

/// One spell level with its maximum, expended and remaining slot count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SpellSlotLevelInfo {
    pub level: i32,
    pub max: i32,
    pub expended: i32,
    pub remaining: i32,
}

/// Pact Magic slots, tracked separately from regular spell slots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PactMagicInfo {
    pub class_id: i32,
    pub slot_level: i32,
    pub max: i32,
    pub expended: i32,
    pub remaining: i32,
}

/// Full spell slot picture for a character.
///
/// `table` is `"none"` when the character has no regular spellcasting class,
/// `"class"` for a single one and `"multiclass"` when two or more are present.
/// `caster_level` holds the class level for a single class and the combined
/// caster level for a multiclass character; it is `null` when no caster level
/// applies or cannot be computed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SpellcastingSlotsResponse {
    pub table: SpellSlotTableKind,
    pub caster_level: Option<i32>,
    pub slots: Vec<SpellSlotLevelInfo>,
    pub pact_magic: Option<PactMagicInfo>,
}

/// Body for updating Pact Magic expended slots.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct UpdatePactSlotsRequest {
    pub expended: i32,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateHitDice {
    pub expended: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ShortRestHealingMode {
    None,
    Rolls,
    Auto,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShortRestHitDieRequest {
    pub die_size: i32,
    pub count: i32,
    #[serde(default)]
    pub rolls: Option<Vec<i32>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShortRestRequest {
    pub healing: ShortRestHealingMode,
    #[serde(default)]
    pub hit_dice: Option<Vec<ShortRestHitDieRequest>>,
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShortRestDieHealing {
    pub die_size: i32,
    pub roll: i32,
    pub con_modifier: i32,
    pub healed: i32,
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShortRestHealingBreakdown {
    pub total: i32,
    pub dice: Vec<ShortRestDieHealing>,
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ShortRestResponse {
    pub character: Character,
    pub healing: ShortRestHealingBreakdown,
    pub hit_dice: CharacterHitDiceResponse,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CharacterClassInfo {
    pub class_id: i32,
    pub class_name: String,
    pub class_source: String,
    pub level: i32,
    pub is_primary: bool,
    pub subclass_id: Option<i32>,
    pub subclass_name: Option<String>,
    pub subclass_short_name: Option<String>,
    pub subclass_source: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AddClassRequest {
    pub class_id: i32,
    #[serde(default)]
    pub ignore_prerequisites: bool,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateClassLevelRequest {
    pub level: i32,
    pub subclass_id: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LevelUpHpMethod {
    Average,
    Roll,
    Auto,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct LevelUpRequest {
    pub hp_method: LevelUpHpMethod,
    pub hp_roll: Option<i32>,
    pub subclass_id: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LevelUpClassInfo {
    pub class_id: i32,
    pub level_before: i32,
    pub level_after: i32,
    pub subclass_id: Option<i32>,
    pub subclass_pending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LevelUpHpGain {
    pub method: String,
    pub base: i32,
    pub con_modifier: i32,
    pub gained: i32,
    pub feature_bonus: i32,
    pub new_max_hp: i32,
    pub new_current_hp: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LevelUpResponse {
    pub character: Character,
    pub class: LevelUpClassInfo,
    pub hp_gain: LevelUpHpGain,
    pub hit_dice: CharacterHitDiceResponse,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct AsiChoice {
    pub id: i64,
    pub character_id: Uuid,
    pub level: i32,
    pub bump_str: i32,
    pub bump_dex: i32,
    pub bump_con: i32,
    pub bump_int: i32,
    pub bump_wis: i32,
    pub bump_cha: i32,
    pub feat_id: Option<i32>,
    pub class_id: Option<i32>,
    pub created_at: chrono::DateTime<Utc>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AsiChoiceRequest {
    pub bump_str: Option<i32>,
    pub bump_dex: Option<i32>,
    pub bump_con: Option<i32>,
    pub bump_int: Option<i32>,
    pub bump_wis: Option<i32>,
    pub bump_cha: Option<i32>,
    pub feat_id: Option<i32>,
    pub source_type: Option<String>,
    pub gained_at_level: Option<i32>,
    /// Class the ASI belongs to. Optional: resolved from the character's classes when omitted.
    #[serde(default)]
    pub class_id: Option<i32>,
}

// ── Progression Manifest ─────────────────────────────────────

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct WeaponMasteryChoice {
    pub id: i64,
    pub character_id: Uuid,
    pub mastery_name: String,
    pub source_level: i32,
    pub created_at: chrono::DateTime<Utc>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ProgressionManifest {
    pub character_id: Uuid,
    pub total_level: i32,
    pub class_name: String,
    pub class_source: String,
    pub decision_points: Vec<DecisionPoint>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct DecisionPoint {
    pub name: String,
    #[serde(rename = "type")]
    pub r#type: String,
    pub level: i32,
    pub choice_type: String,
    pub required_count: i32,
    pub current_choices: Vec<ChoiceDetail>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_slug: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subclass_short_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<serde_json::Value>,
}

#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct ClassLevelInput {
    pub class_name: String,
    pub source_slug: String,
    pub level: i32,
    #[serde(default)]
    pub subclass_short_name: Option<String>,
}

#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct ProgressionPreviewRequest {
    pub classes: Vec<ClassLevelInput>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ProgressionPreviewResponse {
    pub total_level: i32,
    pub decision_points: Vec<DecisionPoint>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ChoiceDetail {
    pub id: String,
    pub description: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── HP clamp ────────────────────────────────────────────────

    #[test]
    fn test_clamp_hp_does_nothing_when_under_max() {
        let mut c = Character {
            id: uuid::Uuid::nil(),
            user_id: uuid::Uuid::nil(),
            name: "test".into(),
            experience_pts: 0,
            race_id: None,
            subrace_id: None,
            background_id: None,
            class_id: None,
            str: 10,
            dex: 10,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
            max_hp: 20,
            current_hp: 14,
            temp_hp: 0,
            inspiration: false,
            notes: None,
            death_saves_successes: 0,
            death_saves_failures: 0,
            cp: 0,
            sp: 0,
            ep: 0,
            gp: 0,
            pp: 0,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            languages: None,
            size: None,
        };
        c.clamp_hp();
        assert_eq!(c.current_hp, 14);
    }

    #[test]
    fn test_clamp_hp_caps_at_max() {
        let mut c = Character {
            id: uuid::Uuid::nil(),
            user_id: uuid::Uuid::nil(),
            name: "test".into(),
            experience_pts: 0,
            race_id: None,
            subrace_id: None,
            background_id: None,
            class_id: None,
            str: 10,
            dex: 10,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
            max_hp: 20,
            current_hp: 99,
            temp_hp: 0,
            inspiration: false,
            notes: None,
            death_saves_successes: 0,
            death_saves_failures: 0,
            cp: 0,
            sp: 0,
            ep: 0,
            gp: 0,
            pp: 0,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            languages: None,
            size: None,
        };
        c.clamp_hp();
        assert_eq!(c.current_hp, 20);
    }

    #[test]
    fn test_clamp_hp_equal_is_fine() {
        let mut c = Character {
            id: uuid::Uuid::nil(),
            user_id: uuid::Uuid::nil(),
            name: "test".into(),
            experience_pts: 0,
            race_id: None,
            subrace_id: None,
            background_id: None,
            class_id: None,
            str: 10,
            dex: 10,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
            max_hp: 20,
            current_hp: 20,
            temp_hp: 0,
            inspiration: false,
            notes: None,
            death_saves_successes: 0,
            death_saves_failures: 0,
            cp: 0,
            sp: 0,
            ep: 0,
            gp: 0,
            pp: 0,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            languages: None,
            size: None,
        };
        c.clamp_hp();
        assert_eq!(c.current_hp, 20);
    }

    // ── Currency validation ─────────────────────────────────────

    #[test]
    fn test_currency_all_zero_is_ok() {
        let c = Character {
            id: uuid::Uuid::nil(),
            user_id: uuid::Uuid::nil(),
            name: "test".into(),
            experience_pts: 0,
            race_id: None,
            subrace_id: None,
            background_id: None,
            class_id: None,
            str: 10,
            dex: 10,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
            max_hp: 20,
            current_hp: 20,
            temp_hp: 0,
            inspiration: false,
            notes: None,
            death_saves_successes: 0,
            death_saves_failures: 0,
            cp: 0,
            sp: 0,
            ep: 0,
            gp: 0,
            pp: 0,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            languages: None,
            size: None,
        };
        assert!(c.validate_currency().is_ok());
    }

    #[test]
    fn test_currency_positive_is_ok() {
        let c = Character {
            id: uuid::Uuid::nil(),
            user_id: uuid::Uuid::nil(),
            name: "test".into(),
            experience_pts: 0,
            race_id: None,
            subrace_id: None,
            background_id: None,
            class_id: None,
            str: 10,
            dex: 10,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
            max_hp: 20,
            current_hp: 20,
            temp_hp: 0,
            inspiration: false,
            notes: None,
            death_saves_successes: 0,
            death_saves_failures: 0,
            cp: 100,
            sp: 50,
            ep: 10,
            gp: 5,
            pp: 2,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            languages: None,
            size: None,
        };
        assert!(c.validate_currency().is_ok());
    }

    #[test]
    fn test_currency_negative_cp_fails() {
        let c = Character {
            id: uuid::Uuid::nil(),
            user_id: uuid::Uuid::nil(),
            name: "test".into(),
            experience_pts: 0,
            race_id: None,
            subrace_id: None,
            background_id: None,
            class_id: None,
            str: 10,
            dex: 10,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
            max_hp: 20,
            current_hp: 20,
            temp_hp: 0,
            inspiration: false,
            notes: None,
            death_saves_successes: 0,
            death_saves_failures: 0,
            cp: -1,
            sp: 0,
            ep: 0,
            gp: 0,
            pp: 0,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            languages: None,
            size: None,
        };
        assert!(c.validate_currency().is_err());
    }

    #[test]
    fn test_currency_negative_gp_fails() {
        let c = Character {
            id: uuid::Uuid::nil(),
            user_id: uuid::Uuid::nil(),
            name: "test".into(),
            experience_pts: 0,
            race_id: None,
            subrace_id: None,
            background_id: None,
            class_id: None,
            str: 10,
            dex: 10,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
            max_hp: 20,
            current_hp: 20,
            temp_hp: 0,
            inspiration: false,
            notes: None,
            death_saves_successes: 0,
            death_saves_failures: 0,
            cp: 5,
            sp: 0,
            ep: 0,
            gp: -10,
            pp: 0,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
            languages: None,
            size: None,
        };
        assert!(c.validate_currency().is_err());
    }

    // ── ASI validation ──────────────────────────────────────────

    #[test]
    fn test_asi_single_stat_plus_2_is_ok() {
        let req = AsiChoiceRequest {
            bump_str: Some(2),
            bump_dex: None,
            bump_con: None,
            bump_int: None,
            bump_wis: None,
            bump_cha: None,
            feat_id: None,
            source_type: None,
            gained_at_level: None,
            class_id: None,
        };
        assert!(req.validate().is_ok());
    }

    #[test]
    fn test_asi_two_stats_plus_1_is_ok() {
        let req = AsiChoiceRequest {
            bump_str: Some(1),
            bump_dex: Some(1),
            bump_con: None,
            bump_int: None,
            bump_wis: None,
            bump_cha: None,
            feat_id: None,
            source_type: None,
            gained_at_level: None,
            class_id: None,
        };
        assert!(req.validate().is_ok());
    }

    #[test]
    fn test_asi_single_stat_plus_3_fails() {
        let req = AsiChoiceRequest {
            bump_str: Some(3),
            bump_dex: None,
            bump_con: None,
            bump_int: None,
            bump_wis: None,
            bump_cha: None,
            feat_id: None,
            source_type: None,
            gained_at_level: None,
            class_id: None,
        };
        assert!(req.validate().is_err());
    }

    #[test]
    fn test_asi_three_stats_fails() {
        let req = AsiChoiceRequest {
            bump_str: Some(1),
            bump_dex: Some(1),
            bump_con: Some(1),
            bump_int: None,
            bump_wis: None,
            bump_cha: None,
            feat_id: None,
            source_type: None,
            gained_at_level: None,
            class_id: None,
        };
        assert!(req.validate().is_err());
    }

    #[test]
    fn test_asi_with_feat_and_bumps_fails() {
        let req = AsiChoiceRequest {
            bump_str: Some(1),
            bump_dex: None,
            bump_con: None,
            bump_int: None,
            bump_wis: None,
            bump_cha: None,
            feat_id: Some(42),
            source_type: None,
            gained_at_level: None,
            class_id: None,
        };
        assert!(req.validate().is_err());
    }

    #[test]
    fn test_asi_feat_only_is_ok() {
        let req = AsiChoiceRequest {
            bump_str: None,
            bump_dex: None,
            bump_con: None,
            bump_int: None,
            bump_wis: None,
            bump_cha: None,
            feat_id: Some(42),
            source_type: None,
            gained_at_level: None,
            class_id: None,
        };
        assert!(req.validate().is_ok());
    }

    #[test]
    fn test_asi_negative_bump_fails() {
        let req = AsiChoiceRequest {
            bump_str: Some(-1),
            bump_dex: None,
            bump_con: None,
            bump_int: None,
            bump_wis: None,
            bump_cha: None,
            feat_id: None,
            source_type: None,
            gained_at_level: None,
            class_id: None,
        };
        assert!(req.validate().is_err());
    }

    #[test]
    fn test_asi_no_bumps_and_no_feat_fails() {
        let req = AsiChoiceRequest {
            bump_str: None,
            bump_dex: None,
            bump_con: None,
            bump_int: None,
            bump_wis: None,
            bump_cha: None,
            feat_id: None,
            source_type: None,
            gained_at_level: None,
            class_id: None,
        };
        assert!(req.validate().is_err());
    }

    #[test]
    fn test_asi_total_3_with_two_stats_fails() {
        let req = AsiChoiceRequest {
            bump_str: Some(2),
            bump_dex: Some(1),
            bump_con: None,
            bump_int: None,
            bump_wis: None,
            bump_cha: None,
            feat_id: None,
            source_type: None,
            gained_at_level: None,
            class_id: None,
        };
        assert!(req.validate().is_err());
    }
}
