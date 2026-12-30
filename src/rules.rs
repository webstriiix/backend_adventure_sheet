use rand::RngCore;
use std::collections::BTreeMap;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum LifeStatus {
    Conscious,
    Dying,
    Stable,
    Dead,
}

impl LifeStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            LifeStatus::Conscious => "conscious",
            LifeStatus::Dying => "dying",
            LifeStatus::Stable => "stable",
            LifeStatus::Dead => "dead",
        }
    }
}

/// Pure function to derive a character's life status from current HP, death save successes, and failures.
/// - current_hp > 0 -> Conscious
/// - current_hp = 0 && failures >= 3 -> Dead (takes precedence over stable)
/// - current_hp = 0 && successes >= 3 -> Stable
/// - current_hp = 0 otherwise -> Dying
#[inline]
pub fn life_status(current_hp: i32, successes: i32, failures: i32) -> LifeStatus {
    if current_hp > 0 {
        LifeStatus::Conscious
    } else if failures >= 3 {
        LifeStatus::Dead
    } else if successes >= 3 {
        LifeStatus::Stable
    } else {
        LifeStatus::Dying
    }
}

/// Combat state representation for damage, healing, temp HP, and death save calculations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CombatState {
    pub max_hp: i32,
    pub current_hp: i32,
    pub temp_hp: i32,
    pub death_save_successes: i32,
    pub death_save_failures: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamageResult {
    pub absorbed_by_temp_hp: i32,
    pub hp_lost: i32,
    pub instant_death: bool,
    pub death_save_failures_added: i32,
}

/// Apply damage according to D&D 2024 (XPHB) rules:
/// - Temp HP absorbs first; leftover damage carries over to HP.
/// - HP cannot drop below 0.
/// - Dropping from > 0 HP to 0 HP resets death save successes and failures to 0.
/// - Instant Death on massive damage: if remainder damage after dropping to 0 >= max_hp.
/// - Damage while already at 0 HP:
///   * Suffers 1 death save failure (2 if critical).
///   * If damage amount >= max_hp, instant death.
///   * If stable, stops being stable (successes reset to 0; failures add).
/// - Instant death sets current_hp = 0, death_save_failures = 3.
pub fn apply_damage(
    state: CombatState,
    amount: i32,
    critical: bool,
) -> (CombatState, DamageResult) {
    let mut new_state = state;
    let safe_amount = amount.max(0);

    // Temp HP absorbs first
    let absorbed = safe_amount.min(new_state.temp_hp);
    new_state.temp_hp = new_state.temp_hp.saturating_sub(absorbed);
    let remaining_damage = safe_amount.saturating_sub(absorbed);

    let mut hp_lost = 0;
    let mut instant_death = false;
    let mut failures_added = 0;

    if state.current_hp > 0 {
        // Character had HP > 0
        if remaining_damage > 0 {
            if remaining_damage >= new_state.current_hp {
                // Drops to 0 HP
                hp_lost = new_state.current_hp;
                let excess = remaining_damage.saturating_sub(new_state.current_hp);
                new_state.current_hp = 0;
                new_state.death_save_successes = 0;
                new_state.death_save_failures = 0;

                // XPHB Massive Damage: excess damage >= max_hp causes instant death
                if excess >= new_state.max_hp && new_state.max_hp > 0 {
                    instant_death = true;
                    new_state.death_save_failures = 3;
                }
            } else {
                new_state.current_hp = new_state.current_hp.saturating_sub(remaining_damage);
                hp_lost = remaining_damage;
            }
        }
    } else {
        // Character was already at 0 HP
        // XPHB: damage at 0 HP adds one death save failure, or two on a critical
        // hit. Damage of at least the HP maximum kills. A Stable creature that is
        // hurt goes back to rolling death saves.
        if safe_amount > 0 {
            if safe_amount >= new_state.max_hp && new_state.max_hp > 0 {
                instant_death = true;
                new_state.death_save_successes = 0;
                new_state.death_save_failures = 3;
                failures_added = 3_i32.saturating_sub(state.death_save_failures).max(0);
            } else {
                // If previously stable (successes >= 3), loses stable status
                new_state.death_save_successes = 0;
                let add = if critical { 2 } else { 1 };
                new_state.death_save_failures =
                    (new_state.death_save_failures.saturating_add(add)).min(3);
                failures_added = add;
            }
        }
    }

    (
        new_state,
        DamageResult {
            absorbed_by_temp_hp: absorbed,
            hp_lost,
            instant_death,
            death_save_failures_added: failures_added,
        },
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealResult {
    pub healed: i32,
    pub revived: bool,
}

/// Apply healing according to D&D 2024 (XPHB) rules:
/// - HP increases and is clamped to max_hp.
/// - If character was at 0 HP (dying, stable, or dead), regaining HP revives/restores them
///   and resets death save successes and failures to 0.
pub fn apply_heal(state: CombatState, amount: i32) -> (CombatState, HealResult) {
    let mut new_state = state;
    let safe_amount = amount.max(0);
    let was_zero = state.current_hp == 0;

    let target_hp = new_state
        .current_hp
        .saturating_add(safe_amount)
        .min(new_state.max_hp);
    let actual_healed = target_hp.saturating_sub(new_state.current_hp);
    new_state.current_hp = target_hp;

    let revived = was_zero && actual_healed > 0;
    if revived {
        new_state.death_save_successes = 0;
        new_state.death_save_failures = 0;
    }

    (
        new_state,
        HealResult {
            healed: actual_healed,
            revived,
        },
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TempHpResult {
    pub previous: i32,
    pub current: i32,
    pub replaced: bool,
}

/// Apply temporary hit points according to D&D 2024 (XPHB) rules:
/// - Temp HP doesn't stack.
/// - Default: take the higher value.
/// - If `replace = true`: replaces old value with new amount.
pub fn apply_temp_hp(
    state: CombatState,
    amount: i32,
    replace: bool,
) -> (CombatState, TempHpResult) {
    let mut new_state = state;
    let safe_amount = amount.max(0);
    let previous = state.temp_hp;

    let current = if replace {
        safe_amount
    } else {
        safe_amount.max(previous)
    };

    new_state.temp_hp = current;
    let replaced_flag = replace || current != previous;

    (
        new_state,
        TempHpResult {
            previous,
            current,
            replaced: replaced_flag,
        },
    )
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DeathSaveOutcome {
    Success,
    Failure,
    CriticalSuccess,
    CriticalFailure,
}

impl DeathSaveOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            DeathSaveOutcome::Success => "success",
            DeathSaveOutcome::Failure => "failure",
            DeathSaveOutcome::CriticalSuccess => "critical_success",
            DeathSaveOutcome::CriticalFailure => "critical_failure",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeathSaveResult {
    pub roll: i32,
    pub outcome: DeathSaveOutcome,
    pub became_stable: bool,
    pub died: bool,
}

/// Apply a death saving throw according to D&D 2024 (XPHB) rules:
/// - Roll 1: critical failure, suffers 2 failures.
/// - Roll 2..=9: failure, suffers 1 failure.
/// - Roll 10..=19: success, gains 1 success.
/// - Roll 20: critical success, regains 1 HP, death saves reset to 0.
/// - 3 successes: becomes stable (successes = 3).
/// - 3 failures: dies (failures = 3).
pub fn apply_death_save(state: CombatState, roll: i32) -> (CombatState, DeathSaveResult) {
    let mut new_state = state;
    let mut became_stable = false;
    let mut died = false;

    let outcome = match roll {
        1 => {
            new_state.death_save_failures =
                (new_state.death_save_failures.saturating_add(2)).min(3);
            if new_state.death_save_failures >= 3 {
                died = true;
            }
            DeathSaveOutcome::CriticalFailure
        }
        2..=9 => {
            new_state.death_save_failures =
                (new_state.death_save_failures.saturating_add(1)).min(3);
            if new_state.death_save_failures >= 3 {
                died = true;
            }
            DeathSaveOutcome::Failure
        }
        10..=19 => {
            new_state.death_save_successes =
                (new_state.death_save_successes.saturating_add(1)).min(3);
            if new_state.death_save_successes >= 3 {
                became_stable = true;
            }
            DeathSaveOutcome::Success
        }
        20 => {
            // Regains 1 HP, successes & failures reset
            new_state.current_hp = 1.min(new_state.max_hp);
            new_state.death_save_successes = 0;
            new_state.death_save_failures = 0;
            DeathSaveOutcome::CriticalSuccess
        }
        _ => DeathSaveOutcome::Failure,
    };

    (
        new_state,
        DeathSaveResult {
            roll,
            outcome,
            became_stable,
            died,
        },
    )
}
/// Floor division of `(score - 10) / 2`.
///
/// In Rust integer arithmetic, `(score - 10).div_euclid(2)` rounds towards negative infinity,
/// ensuring that odd scores below 10 calculate correctly (e.g., 9 -> -1, 7 -> -2, 1 -> -5).
#[inline]
pub fn ability_modifier(score: i32) -> i32 {
    (score - 10).div_euclid(2)
}

/// Fixed (average) HP gain per level for each die size per XPHB Chapter 2
/// "Fixed Hit Points by Class table":
/// d6 -> 4, d8 -> 5, d10 -> 6, d12 -> 7.
/// Mathematical formula: die_size / 2 + 1.
#[inline]
pub fn fixed_hp_per_level(die_size: i32) -> i32 {
    die_size / 2 + 1
}

/// Calculate HP gained when gaining a level per XPHB Chapter 2:
/// the hit die roll (or the class's fixed value) plus the Constitution modifier,
/// and never less than 1.
///
/// Returns gained HP (minimum 1).
#[inline]
pub fn calculate_level_up_hp_gain(base: i32, con_modifier: i32) -> i32 {
    (base + con_modifier).max(1)
}

/// Hit dice entry representing total, expended, and remaining hit dice for a specific die size.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct HitDieEntry {
    pub die_size: i32,
    pub total: i32,
    pub expended: i32,
    pub remaining: i32,
}

/// Pure function to calculate total hit dice per die size from a list of `(hit_die, level)`.
/// Sums levels for duplicate die sizes. Returns a sorted map by `die_size`.
/// Roll a die with given size (1..=die_size) using the provided RNG.
pub fn roll_die<R: RngCore>(rng: &mut R, die_size: i32) -> i32 {
    let range = die_size as u64;
    (rng.next_u64() % range) as i32 + 1
}

pub fn calculate_hit_dice_totals(class_levels: &[(i32, i32)]) -> BTreeMap<i32, i32> {
    let mut totals = BTreeMap::new();
    for &(die_size, level) in class_levels {
        if die_size > 0 && level > 0 {
            *totals.entry(die_size).or_insert(0) += level;
        }
    }
    totals
}

/// Pure function to combine total hit dice with expended counts.
///
/// Only die sizes present in `totals` (with total > 0) are included, sorted ascending by die size.
/// `remaining = max(0, total - expended)`.
/// If `expended > total` in existing data, it does not crash: `remaining` is clamped to 0.
pub fn calculate_hit_dice_state(
    totals: &BTreeMap<i32, i32>,
    expended_map: &std::collections::HashMap<i32, i32>,
) -> Vec<HitDieEntry> {
    totals
        .iter()
        .filter(|&(_, &total)| total > 0)
        .map(|(&die_size, &total)| {
            let expended = expended_map.get(&die_size).copied().unwrap_or(0);
            let remaining = (total - expended).max(0);
            HitDieEntry {
                die_size,
                total,
                expended,
                remaining,
            }
        })
        .collect()
}

/// Fetch character hit dice info (total, expended, remaining) for a specific character from a PgPool.
pub async fn fetch_character_hit_dice(
    pool: &sqlx::PgPool,
    character_id: uuid::Uuid,
) -> Result<Vec<HitDieEntry>, sqlx::Error> {
    // 1. Fetch class levels and hit dies
    let class_rows = sqlx::query!(
        r#"
        SELECT c.hit_die, cc.level
        FROM character_classes cc
        JOIN classes c ON c.id = cc.class_id
        WHERE cc.character_id = $1
        ORDER BY c.hit_die ASC
        "#,
        character_id
    )
    .fetch_all(pool)
    .await?;

    let class_levels: Vec<(i32, i32)> = class_rows
        .into_iter()
        .map(|row| (row.hit_die, row.level))
        .collect();

    let totals = calculate_hit_dice_totals(&class_levels);
    if totals.is_empty() {
        return Ok(Vec::new());
    }

    // 2. Fetch expended hit dice
    let expended_rows = sqlx::query!(
        r#"
        SELECT die_size, expended
        FROM character_hit_dice
        WHERE character_id = $1
        "#,
        character_id
    )
    .fetch_all(pool)
    .await?;

    let mut expended_map = std::collections::HashMap::new();
    for row in expended_rows {
        expended_map.insert(row.die_size, row.expended);
    }

    Ok(calculate_hit_dice_state(&totals, &expended_map))
}

/// Fetch character hit dice info (total, expended, remaining) inside an active transaction.
pub async fn fetch_character_hit_dice_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    character_id: uuid::Uuid,
) -> Result<Vec<HitDieEntry>, sqlx::Error> {
    let class_rows = sqlx::query!(
        r#"
        SELECT c.hit_die, cc.level
        FROM character_classes cc
        JOIN classes c ON c.id = cc.class_id
        WHERE cc.character_id = $1
        ORDER BY c.hit_die ASC
        "#,
        character_id
    )
    .fetch_all(&mut **tx)
    .await?;

    let class_levels: Vec<(i32, i32)> = class_rows
        .into_iter()
        .map(|row| (row.hit_die, row.level))
        .collect();

    let totals = calculate_hit_dice_totals(&class_levels);
    if totals.is_empty() {
        return Ok(Vec::new());
    }

    let expended_rows = sqlx::query!(
        r#"
        SELECT die_size, expended
        FROM character_hit_dice
        WHERE character_id = $1
        "#,
        character_id
    )
    .fetch_all(&mut **tx)
    .await?;

    let mut expended_map = std::collections::HashMap::new();
    for row in expended_rows {
        expended_map.insert(row.die_size, row.expended);
    }

    Ok(calculate_hit_dice_state(&totals, &expended_map))
}

// ── Batch 3 Pure Rule Functions ──────────────────────────────────────────

/// Proficiency bonus according to character total level.
/// Rule source: XPHB Character Advancement table (book-xphb.json, p. 24 / variantrules.json).
///
/// Formula: `2 + (level - 1) / 4`.
/// Total level lower-bounded at 1 (characters with total_level 0 receive PB +2).
#[inline]
pub fn proficiency_bonus(total_level: i32) -> i32 {
    let effective_level = total_level.max(1);
    2 + (effective_level - 1) / 4
}

/// Skill check modifier calculation.
/// Rule source: XPHB Skill (variantrules.json, p. 374) and Expertise (p. 367).
///
/// - Non-proficient: `ability_mod`
/// - Proficient: `ability_mod + proficiency_bonus`
/// - Expertise: `ability_mod + 2 * proficiency_bonus`
#[inline]
pub fn skill_modifier(
    ability_mod: i32,
    proficiency_bonus: i32,
    proficient: bool,
    expertise: bool,
) -> i32 {
    if expertise {
        ability_mod + 2 * proficiency_bonus
    } else if proficient {
        ability_mod + proficiency_bonus
    } else {
        ability_mod
    }
}

/// Saving throw modifier calculation.
/// Rule source: XPHB Saving Throw (variantrules.json, p. 373 & book-xphb.json p. 11/238).
///
/// - Proficient: `ability_mod + proficiency_bonus`
/// - Non-proficient: `ability_mod`
#[inline]
pub fn saving_throw_modifier(ability_mod: i32, proficiency_bonus: i32, proficient: bool) -> i32 {
    if proficient {
        ability_mod + proficiency_bonus
    } else {
        ability_mod
    }
}

/// Spell save DC calculation.
/// Rule source: XPHB Saving Throws (book-xphb.json, p. 238, 8 + PB + spellcasting ability mod).
#[inline]
pub fn spell_save_dc(proficiency_bonus: i32, spellcasting_ability_mod: i32) -> i32 {
    8 + proficiency_bonus + spellcasting_ability_mod
}

/// Spell attack bonus calculation.
/// Rule source: XPHB Attack Rolls (book-xphb.json, p. 238, PB + spellcasting ability mod).
#[inline]
pub fn spell_attack_bonus(proficiency_bonus: i32, spellcasting_ability_mod: i32) -> i32 {
    proficiency_bonus + spellcasting_ability_mod
}

/// Category of armor based on item classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmorCategory {
    Light,
    Medium,
    Heavy,
}

/// Parse item `type` column into an `ArmorCategory` if it is an armor item.
/// Rule source: XPHB Armor (book-xphb.json p. 238 / items.json item types "LA", "MA", "HA").
pub fn parse_armor_category(item_type: &str) -> Option<ArmorCategory> {
    let base = item_type.split('|').next().unwrap_or(item_type).trim();
    match base {
        "LA" => Some(ArmorCategory::Light),
        "MA" => Some(ArmorCategory::Medium),
        "HA" => Some(ArmorCategory::Heavy),
        _ => None,
    }
}

/// Check if item `type` represents a shield ("S" or "S|...").
/// Rule source: XPHB Armor & Shields (items.json item type "S").
pub fn is_shield(item_type: &str) -> bool {
    let base = item_type.split('|').next().unwrap_or(item_type).trim();
    base == "S"
}

/// Calculate Armor Class (AC) given armor category, base AC, shield bonus, and DEX modifier.
/// Rule source: XPHB Armor Class (variantrules.json p. 361 & book-xphb.json Armor table p. 238).
///
/// - Unarmored (no armor): `10 + dex_mod`
/// - Light armor: `base_ac + dex_mod`
/// - Medium armor: `base_ac + dex_mod.min(2)` (DEX mod capped at +2, negative DEX subtracts)
/// - Heavy armor: `base_ac` (DEX modifier does not apply)
/// - Shield: adds `shield_bonus` to total AC
///
/// Returns `(total_ac, source)` where source is `"armor"` if armor is worn, or `"unarmored"` otherwise.
pub fn calculate_armor_class(
    armor_category: Option<ArmorCategory>,
    armor_base_ac: Option<i32>,
    shield_bonus: i32,
    dex_mod: i32,
) -> (i32, &'static str) {
    let (base_ac, source) = match (armor_category, armor_base_ac) {
        (Some(ArmorCategory::Light), Some(ac)) => (ac + dex_mod, "armor"),
        (Some(ArmorCategory::Medium), Some(ac)) => (ac + dex_mod.min(2), "armor"),
        (Some(ArmorCategory::Heavy), Some(ac)) => (ac, "armor"),
        _ => (10 + dex_mod, "unarmored"),
    };
    (base_ac + shield_bonus, source)
}

/// Minimum ability score required to multiclass into or out of a class per
/// D&D 2024 / XPHB Chapter 2, "Multiclassing > Prerequisites" (page 44):
/// it applies to the primary ability of the new class and of every class the
/// character already has.
pub const MULTICLASS_MINIMUM_SCORE: i32 = 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbilityScores {
    pub str: i32,
    pub dex: i32,
    pub con: i32,
    pub int: i32,
    pub wis: i32,
    pub cha: i32,
}

impl AbilityScores {
    pub fn get(&self, ab: &str) -> i32 {
        match ab.to_lowercase().as_str() {
            "str" | "strength" => self.str,
            "dex" | "dexterity" => self.dex,
            "con" | "constitution" => self.con,
            "int" | "intelligence" => self.int,
            "wis" | "wisdom" => self.wis,
            "cha" | "charisma" => self.cha,
            _ => 0,
        }
    }
}

pub fn ability_full_name(ab: &str) -> &'static str {
    match ab.to_lowercase().as_str() {
        "str" | "strength" => "Strength",
        "dex" | "dexterity" => "Dexterity",
        "con" | "constitution" => "Constitution",
        "int" | "intelligence" => "Intelligence",
        "wis" | "wisdom" => "Wisdom",
        "cha" | "charisma" => "Charisma",
        _ => "Unknown",
    }
}

/// Standard D&D ability order, used to keep prerequisite alternatives and
/// error messages in a stable, non-random order.
const STANDARD_ABILITY_ORDER: [&str; 6] = ["str", "dex", "con", "int", "wis", "cha"];

fn ability_rank(ab: &str) -> usize {
    STANDARD_ABILITY_ORDER
        .iter()
        .position(|&a| a == ab)
        .unwrap_or(usize::MAX)
}

/// Parsed multiclass requirement for a class.
/// `alternatives`: Outer Vec represents OR (any alternative group satisfied passes).
/// Inner Vec represents AND (all abilities in the group must have score >= required).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MulticlassRequirement {
    pub class_name: String,
    pub alternatives: Vec<Vec<(String, i32)>>,
}

/// Parse class prerequisite requirements from optional `multiclass_requirements`
/// and `primary_ability_groups` JSON values.
pub fn parse_multiclass_requirement(
    class_name: &str,
    multiclass_requirements: Option<&serde_json::Value>,
    primary_ability_groups: Option<&serde_json::Value>,
) -> MulticlassRequirement {
    // 1. Check multiclass_requirements
    if let Some(val) = multiclass_requirements {
        let req_obj = val.get("requirements").unwrap_or(val);

        // An "or" array lists alternatives. Every key inside every object of the
        // array is its own alternative (PHB 2014 Fighter: "Strength 13 or Dexterity 13"),
        // so `{"or": [{"dex": 13, "str": 13}]}` yields [[dex 13], [str 13]].
        if let Some(or_arr) = req_obj.get("or").and_then(|v| v.as_array()) {
            let mut alternatives = Vec::new();
            for item in or_arr {
                if let Some(obj) = item.as_object() {
                    let mut keys: Vec<(&String, &serde_json::Value)> = obj.iter().collect();
                    keys.sort_by_key(|(k, _)| ability_rank(k));
                    for (k, v) in keys {
                        if let Some(min) = v.as_i64() {
                            alternatives.push(vec![(k.to_lowercase(), min as i32)]);
                        }
                    }
                }
            }
            if !alternatives.is_empty() {
                return MulticlassRequirement {
                    class_name: class_name.to_string(),
                    alternatives,
                };
            }
        }

        if let Some(obj) = req_obj.as_object() {
            let mut group = Vec::new();
            for (k, v) in obj {
                if let Some(min) = v.as_i64() {
                    group.push((k.to_lowercase(), min as i32));
                }
            }
            if !group.is_empty() {
                return MulticlassRequirement {
                    class_name: class_name.to_string(),
                    alternatives: vec![group],
                };
            }
        }
    }

    // 2. Check primary_ability_groups (e.g. [["str"], ["dex"]] or [["dex", "wis"]])
    if let Some(arr) = primary_ability_groups.and_then(|v| v.as_array()) {
        let mut alternatives = Vec::new();
        for group_val in arr {
            if let Some(group_arr) = group_val.as_array() {
                let group: Vec<(String, i32)> = group_arr
                    .iter()
                    .filter_map(|v| {
                        v.as_str()
                            .map(|s| (s.to_lowercase(), MULTICLASS_MINIMUM_SCORE))
                    })
                    .collect();
                if !group.is_empty() {
                    alternatives.push(group);
                }
            }
        }
        if !alternatives.is_empty() {
            return MulticlassRequirement {
                class_name: class_name.to_string(),
                alternatives,
            };
        }
    }

    // 3. Fallback: no known requirements
    MulticlassRequirement {
        class_name: class_name.to_string(),
        alternatives: Vec::new(),
    }
}

/// Check if ability scores meet the multiclass requirement.
/// Returns Ok(()) if satisfied, or Err(message) with human-readable English explanation.
pub fn check_multiclass_prerequisite(
    scores: &AbilityScores,
    req: &MulticlassRequirement,
) -> Result<(), String> {
    if req.alternatives.is_empty() {
        return Ok(());
    }

    let passes = req.alternatives.iter().any(|group| {
        group
            .iter()
            .all(|(ability, min)| scores.get(ability) >= *min)
    });

    if passes {
        Ok(())
    } else {
        let alt_strs: Vec<String> = req
            .alternatives
            .iter()
            .map(|group| {
                let parts: Vec<String> = group
                    .iter()
                    .map(|(ab, min)| format!("{} {}", ability_full_name(ab), min))
                    .collect();
                parts.join(" and ")
            })
            .collect();

        let requirement_text = alt_strs.join(" or ");
        Err(format!("{} requires {}", req.class_name, requirement_text))
    }
}

// ── Spell slots ──────────────────────────────────────────────────────────────

/// How a class contributes to the combined caster level used for the
/// Multiclass Spellcaster table.
///
/// Source: `adventure_sheet_json/data/book/book-xphb.json`, Chapter 2,
/// *Multiclassing > Class Features > Spellcasting > Spell Slots* (id `116`):
/// the combined caster level is the sum of
/// - every Bard, Cleric, Druid, Sorcerer and Wizard level,
/// - half of the Paladin and Ranger levels, rounded up,
/// - a third of the Fighter (Eldritch Knight) and Rogue (Arcane Trickster)
///   levels, rounded down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CasterProgression {
    /// Counts every level toward the combined caster level.
    Full,
    /// Counts half the levels, rounded up.
    Half,
    /// Pact Magic class: contributes no levels to the combined caster level.
    Pact,
    /// Third caster (Eldritch Knight / Arcane Trickster): one third of levels,
    /// rounded down.
    Third,
}

/// Map the `classes.caster_progression` column value to a [`CasterProgression`].
///
/// The column stores the 5etools `casterProgression` label. `full`, `1/2` and
/// `pact` map directly. The `artificer` label cannot be resolved from the
/// label alone because it is used by the XPHB Paladin and Ranger as well as
/// by the Artificer; use [`caster_progression_for_class`] for that label.
pub fn caster_progression_from_label(label: Option<&str>) -> Option<CasterProgression> {
    match label {
        Some("full") => Some(CasterProgression::Full),
        Some("1/2") => Some(CasterProgression::Half),
        Some("1/3") => Some(CasterProgression::Third),
        Some("pact") => Some(CasterProgression::Pact),
        Some("artificer") => None,
        _ => None,
    }
}

/// Resolve the caster category of a class from its label and its name.
///
/// The `artificer` label needs the class name to be resolved. It is used by:
///
/// - **Paladin (XPHB) and Ranger (XPHB)**, which the XPHB book calls half
///   casters for multiclassing, rounded up (book-xphb.json, Chapter 2, Multiclassing > Class
///   Features > Spellcasting > Spell Slots, id `116`). Their own slot tables
///   start at level 1, unlike the 2014 Paladin and Ranger which start at
///   level 2.
/// - **Artificer (TCE, EFA) and Spellcaster Sidekick (TCE)**, for which no
///   multiclass spell slot rule exists in any book in this repository, so they
///   stay unresolved and are skipped by the caller.
///
/// The Paladin and Ranger case is a technical decision: the label is a 5etools
/// artifact and the rule book text is the authority for the half caster
/// weight.
pub fn caster_progression_for_class(
    label: Option<&str>,
    class_name: &str,
) -> Option<CasterProgression> {
    if label == Some("artificer") {
        return match class_name {
            "Paladin" | "Ranger" => Some(CasterProgression::Half),
            _ => None,
        };
    }
    caster_progression_from_label(label)
}

/// How half caster levels are rounded when computing the combined caster level.
///
/// XPHB 2024 (book-xphb.json, Chapter 2, Multiclassing > Class Features >
/// Spellcasting > Spell Slots, id `116`) rounds up.
///
/// PHB 2014 (book-phb.json, Multiclassing > Class Features > Spellcasting >
/// Spell Slots, id `0ff`) rounds down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HalfCasterRounding {
    /// 2024 rules: round up.
    RoundUp,
    /// 2014 rules: round down.
    RoundDown,
}

/// Half caster rounding that applies to a class, decided by its source.
///
/// The 2014 Player's Handbook rounds half caster levels down, the 2024 Player's
/// Handbook rounds them up. The combined Multiclass Spellcaster table itself
/// is identical in both books, only the rounding differs. Other sources follow
/// the 2024 rules, which are the target content of this project.
pub fn half_caster_rounding_from_source(source_slug: Option<&str>) -> HalfCasterRounding {
    match source_slug {
        Some("PHB") => HalfCasterRounding::RoundDown,
        _ => HalfCasterRounding::RoundUp,
    }
}

/// Contribution of one class to the combined caster level.
///
/// Pact Magic classes contribute nothing. Half casters contribute
/// `ceil(level / 2)` under the 2024 rules and `floor(level / 2)` under the
/// 2014 rules; use [`caster_level_contribution_with_rounding`] when the class
/// source is known. Third casters contribute `floor(level / 3)` per
/// `adventure_sheet_json/data/book/book-xphb.json` (Chapter 2, Spell Slots, line 6362).
/// Applying `floor(level / 3)` to Scholar (Tactician) is an assumption because Scholar
/// is not mentioned in XPHB multiclass rules.
pub fn caster_level_contribution(progression: CasterProgression, class_level: i32) -> i32 {
    caster_level_contribution_with_rounding(progression, class_level, HalfCasterRounding::RoundUp)
}

/// Contribution of one class to the combined caster level, with an explicit
/// half caster rounding.
pub fn caster_level_contribution_with_rounding(
    progression: CasterProgression,
    class_level: i32,
    rounding: HalfCasterRounding,
) -> i32 {
    match progression {
        CasterProgression::Full => class_level,
        CasterProgression::Half => match rounding {
            HalfCasterRounding::RoundUp => class_level.div_euclid(2) + (class_level % 2),
            HalfCasterRounding::RoundDown => class_level.div_euclid(2),
        },
        CasterProgression::Third => class_level / 3,
        CasterProgression::Pact => 0,
    }
}

/// "Multiclass Spellcaster: Spell Slots per Spell Level" from
/// `adventure_sheet_json/data/book/book-xphb.json`, Chapter 2,
/// *Multiclassing > Class Features > Spellcasting > Spellcasting* (id `113`).
/// Row index is the combined caster level minus one; each row lists the number
/// of slots for spell levels 1 through 9.
pub const MULTICLASS_SPELL_SLOTS: [[i32; 9]; 20] = [
    [2, 0, 0, 0, 0, 0, 0, 0, 0], // level 1
    [3, 0, 0, 0, 0, 0, 0, 0, 0], // level 2
    [4, 2, 0, 0, 0, 0, 0, 0, 0], // level 3
    [4, 3, 0, 0, 0, 0, 0, 0, 0], // level 4
    [4, 3, 2, 0, 0, 0, 0, 0, 0], // level 5
    [4, 3, 3, 0, 0, 0, 0, 0, 0], // level 6
    [4, 3, 3, 1, 0, 0, 0, 0, 0], // level 7
    [4, 3, 3, 2, 0, 0, 0, 0, 0], // level 8
    [4, 3, 3, 3, 1, 0, 0, 0, 0], // level 9
    [4, 3, 3, 3, 2, 0, 0, 0, 0], // level 10
    [4, 3, 3, 3, 2, 1, 0, 0, 0], // level 11
    [4, 3, 3, 3, 2, 1, 0, 0, 0], // level 12
    [4, 3, 3, 3, 2, 1, 1, 0, 0], // level 13
    [4, 3, 3, 3, 2, 1, 1, 0, 0], // level 14
    [4, 3, 3, 3, 2, 1, 1, 1, 0], // level 15
    [4, 3, 3, 3, 2, 1, 1, 1, 0], // level 16
    [4, 3, 3, 3, 2, 1, 1, 1, 1], // level 17
    [4, 3, 3, 3, 3, 1, 1, 1, 1], // level 18
    [4, 3, 3, 3, 3, 2, 1, 1, 1], // level 19
    [4, 3, 3, 3, 3, 2, 2, 1, 1], // level 20
];

/// Third caster standard progression table (derived from Eldritch Knight / Arcane Trickster
/// and Scholar subclass progression in the data).
/// Each row has 4 spell levels: [level 1, level 2, level 3, level 4].
///
/// Subclass third-caster rule citation: `adventure_sheet_json/data/book/book-xphb.json`
/// (Chapter 2, Spell Slots, line 6362): a third of the class levels, rounded down.
///
/// NOTE on Scholar (Tactician): Scholar is not explicitly mentioned in the XPHB
/// multiclassing rules (which only name Fighter/Eldritch Knight and Rogue/Arcane Trickster).
/// Treating Scholar as a 1/3 caster contributing floor(level / 3) is a technical ASSUMPTION
/// because its subclass slot progression in class-tactician-r20.json is identical to the 1/3
/// caster table.
pub const THIRD_CASTER_SPELL_SLOTS: [[i32; 4]; 20] = [
    [0, 0, 0, 0], // level 1
    [0, 0, 0, 0], // level 2
    [2, 0, 0, 0], // level 3
    [3, 0, 0, 0], // level 4
    [3, 0, 0, 0], // level 5
    [3, 0, 0, 0], // level 6
    [4, 2, 0, 0], // level 7
    [4, 2, 0, 0], // level 8
    [4, 2, 0, 0], // level 9
    [4, 3, 0, 0], // level 10
    [4, 3, 0, 0], // level 11
    [4, 3, 0, 0], // level 12
    [4, 3, 2, 0], // level 13
    [4, 3, 2, 0], // level 14
    [4, 3, 2, 0], // level 15
    [4, 3, 3, 0], // level 16
    [4, 3, 3, 0], // level 17
    [4, 3, 3, 0], // level 18
    [4, 3, 3, 1], // level 19
    [4, 3, 3, 1], // level 20
];

/// Maximum number of slots per spell level for a single class.
///
/// `spell_slots` is the class's own `rowsSpellProgression` table: an array
/// indexed by class level minus one, where each entry lists the number of
/// slots for spell levels 1 through 9.
/// Maximum number of slots per spell level for a single class.
///
/// `spell_slots` is the class's or subclass's own `rowsSpellProgression` table: an array
/// indexed by class level minus one, where each entry lists the number of
/// slots for spell levels 1 through 9.
/// If `spell_slots` is empty but `is_third_caster` is true and `class_level >= 3`,
/// falls back to [`THIRD_CASTER_SPELL_SLOTS`].
pub fn single_class_slots_with_fallback(
    spell_slots: &[Vec<i32>],
    class_level: i32,
    is_third_caster: bool,
) -> Vec<i32> {
    if class_level < 1 {
        return vec![0; 9];
    }
    let res = single_class_slots(spell_slots, class_level);
    if res.iter().all(|&v| v == 0) && is_third_caster && (1..=20).contains(&class_level) {
        let row = THIRD_CASTER_SPELL_SLOTS[class_level as usize - 1];
        let mut out = vec![0i32; 9];
        for (i, v) in row.iter().enumerate() {
            out[i] = *v;
        }
        return out;
    }
    res
}

pub fn single_class_slots(spell_slots: &[Vec<i32>], class_level: i32) -> Vec<i32> {
    if class_level < 1 {
        return vec![0; 9];
    }
    match spell_slots.get(class_level as usize - 1) {
        Some(row) => {
            let mut out = vec![0i32; 9];
            for (i, v) in row.iter().take(9).enumerate() {
                out[i] = *v;
            }
            out
        }
        None => vec![0; 9],
    }
}

/// Maximum number of slots per spell level for a combined caster level,
/// looked up in the Multiclass Spellcaster table.
///
/// Returns `None` when the combined caster level is outside 1..=20.
pub fn multiclass_slots(caster_level: i32) -> Option<Vec<i32>> {
    if !(1..=20).contains(&caster_level) {
        return None;
    }
    Some(MULTICLASS_SPELL_SLOTS[caster_level as usize - 1].to_vec())
}

/// Pact Magic slots for a Warlock class level.
///
/// Read from the Warlock Features table `class_table`, whose rows are indexed
/// by class level minus one and whose columns are
/// `[Invocations, Cantrips, Prepared Spells, Spell Slots, Slot Level]`.
/// All Pact Magic slots of a Warlock share one slot level.
///
/// Source: `adventure_sheet_json/data/class/class-warlock.json`, XPHB
/// `classTableGroups` row columns "Spell Slots" and "Slot Level".
pub fn pact_magic_slots(class_table: &[serde_json::Value], class_level: i32) -> Option<(i32, i32)> {
    if class_level < 1 {
        return None;
    }
    let group = class_table.first()?;
    let rows = group.get("rows")?.as_array()?;
    let row = rows.get(class_level as usize - 1)?.as_array()?;
    // Columns: [Invocations, Cantrips, Prepared Spells, Spell Slots, Slot Level]
    let max = row.get(3)?.as_i64()? as i32;
    let slot_level = row.get(4)?.as_i64()? as i32;
    Some((max, slot_level))
}

/// Sources that contribute flat or per-level bonuses to a character's maximum HP.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HpBonusSources {
    pub total_level: i32,
    pub tough: bool,
    pub boon_of_fortitude: bool,
    pub dwarven: bool,
    pub draconic_sorcerer_level: i32,
}

/// Calculates the total max HP bonus from feats, species/subrace, and subclass features.
pub fn max_hp_bonus(sources: &HpBonusSources) -> i32 {
    let mut bonus = 0;
    if sources.tough {
        bonus += 2 * sources.total_level;
    }
    if sources.boon_of_fortitude {
        bonus += 40;
    }
    if sources.dwarven {
        bonus += sources.total_level;
    }
    if sources.draconic_sorcerer_level > 0 {
        bonus += sources.draconic_sorcerer_level;
    }
    bonus
}

/// Ability score increases granted when a class reaches level 20.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capstone {
    pub first: &'static str,
    pub second: &'static str,
    pub amount: i32,
    pub cap: i32,
}

/// Returns the level 20 ability score increases for a class and source slug, if any.
pub fn capstone_scores(class_name: &str, source_slug: &str) -> Option<Capstone> {
    match (class_name, source_slug) {
        ("Barbarian", "PHB") => Some(Capstone {
            first: "str",
            second: "con",
            amount: 4,
            cap: 24,
        }),
        ("Barbarian", "XPHB") => Some(Capstone {
            first: "str",
            second: "con",
            amount: 4,
            cap: 25,
        }),
        ("Monk", "XPHB") => Some(Capstone {
            first: "dex",
            second: "wis",
            amount: 4,
            cap: 25,
        }),
        _ => None,
    }
}

/// Calculates how much an ability score increases without exceeding `cap`.
/// Scores already at or above `cap` are not reduced.
pub fn capped_increase(score: i32, amount: i32, cap: i32) -> i32 {
    amount.min((cap - score).max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ability_modifier_full_table_1_to_30() {
        let expected = [
            (1, -5),
            (2, -4),
            (3, -4),
            (4, -3),
            (5, -3),
            (6, -2),
            (7, -2),
            (8, -1),
            (9, -1),
            (10, 0),
            (11, 0),
            (12, 1),
            (13, 1),
            (14, 2),
            (15, 2),
            (16, 3),
            (17, 3),
            (18, 4),
            (19, 4),
            (20, 5),
            (21, 5),
            (22, 6),
            (23, 6),
            (24, 7),
            (25, 7),
            (26, 8),
            (27, 8),
            (28, 9),
            (29, 9),
            (30, 10),
        ];

        for (score, expected_mod) in expected {
            assert_eq!(
                ability_modifier(score),
                expected_mod,
                "score {score} should have modifier {expected_mod}"
            );
        }
    }

    #[test]
    fn test_calculate_hit_dice_totals_single_class() {
        // Wizard level 3 -> 3d6
        let totals = calculate_hit_dice_totals(&[(6, 3)]);
        assert_eq!(totals.get(&6), Some(&3));
        assert_eq!(totals.len(), 1);
    }

    #[test]
    fn test_calculate_hit_dice_totals_multiclass_same_die() {
        // Fighter (d10) level 5 + Paladin (d10) level 3 -> 8d10
        let totals = calculate_hit_dice_totals(&[(10, 5), (10, 3)]);
        assert_eq!(totals.get(&10), Some(&8));
        assert_eq!(totals.len(), 1);
    }

    #[test]
    fn test_calculate_hit_dice_totals_multiclass_different_die() {
        // Fighter (d10) level 5 + Rogue (d8) level 3 + Wizard (d6) level 2
        let totals = calculate_hit_dice_totals(&[(10, 5), (8, 3), (6, 2)]);
        assert_eq!(totals.get(&6), Some(&2));
        assert_eq!(totals.get(&8), Some(&3));
        assert_eq!(totals.get(&10), Some(&5));
        assert_eq!(totals.len(), 3);
    }

    #[test]
    fn test_calculate_hit_dice_totals_classless() {
        let totals = calculate_hit_dice_totals(&[]);
        assert!(totals.is_empty());
    }

    #[test]
    fn test_calculate_hit_dice_totals_level_20() {
        // Barbarian level 20 -> 20d12
        let totals = calculate_hit_dice_totals(&[(12, 20)]);
        assert_eq!(totals.get(&12), Some(&20));
    }

    #[test]
    fn test_calculate_hit_dice_state_expended_and_overflow() {
        let mut totals = BTreeMap::new();
        totals.insert(6, 3);
        totals.insert(8, 2);

        let mut expended = std::collections::HashMap::new();
        expended.insert(6, 1);
        expended.insert(8, 5); // expended > total: legacy/corrupted data

        let state = calculate_hit_dice_state(&totals, &expended);
        assert_eq!(
            state,
            vec![
                HitDieEntry {
                    die_size: 6,
                    total: 3,
                    expended: 1,
                    remaining: 2
                },
                HitDieEntry {
                    die_size: 8,
                    total: 2,
                    expended: 5,
                    remaining: 0 // max(0, 2 - 5) = 0, no panic/crash
                }
            ]
        );
    }

    #[test]
    fn test_proficiency_bonus_levels_1_to_20_and_boundaries() {
        // Expected PB from XPHB Character Advancement table:
        // L1-4: 2, L5-8: 3, L9-12: 4, L13-16: 5, L17-20: 6
        let expected_table = [
            (1, 2),
            (2, 2),
            (3, 2),
            (4, 2), // boundary 4 -> 2
            (5, 3), // boundary 5 -> 3
            (6, 3),
            (7, 3),
            (8, 3), // boundary 8 -> 3
            (9, 4), // boundary 9 -> 4
            (10, 4),
            (11, 4),
            (12, 4), // boundary 12 -> 4
            (13, 5), // boundary 13 -> 5
            (14, 5),
            (15, 5),
            (16, 5), // boundary 16 -> 5
            (17, 6), // boundary 17 -> 6
            (18, 6),
            (19, 6),
            (20, 6),
        ];

        for (lvl, expected_pb) in expected_table {
            assert_eq!(
                proficiency_bonus(lvl),
                expected_pb,
                "Level {lvl} should have PB {expected_pb}"
            );
        }

        // Lower bound test: classless character with level 0
        assert_eq!(
            proficiency_bonus(0),
            2,
            "Level 0 character lower-bounds to PB 2"
        );
        assert_eq!(
            proficiency_bonus(-5),
            2,
            "Negative level lower-bounds to PB 2"
        );
    }

    #[test]
    fn test_skill_modifier() {
        let pb = 3;
        let dex_mod = 2;

        // Non-proficient: ability_mod only
        assert_eq!(skill_modifier(dex_mod, pb, false, false), 2);

        // Proficient: ability_mod + pb
        assert_eq!(skill_modifier(dex_mod, pb, true, false), 5);

        // Expertise: ability_mod + 2 * pb
        assert_eq!(skill_modifier(dex_mod, pb, true, true), 8);

        // Expertise flag true overrides proficient false
        assert_eq!(skill_modifier(dex_mod, pb, false, true), 8);

        // Negative modifier with expertise
        assert_eq!(skill_modifier(-1, 2, true, true), 3);
    }

    #[test]
    fn test_saving_throw_modifier() {
        let pb = 2;
        let con_mod = 3;

        // Non-proficient
        assert_eq!(saving_throw_modifier(con_mod, pb, false), 3);

        // Proficient
        assert_eq!(saving_throw_modifier(con_mod, pb, true), 5);

        // Negative ability modifier
        assert_eq!(saving_throw_modifier(-1, 2, true), 1);
        assert_eq!(saving_throw_modifier(-1, 2, false), -1);
    }

    #[test]
    fn test_spell_save_dc_and_attack_bonus() {
        // Wizard L3: PB 2, INT 16 (+3)
        assert_eq!(spell_save_dc(2, 3), 13);
        assert_eq!(spell_attack_bonus(2, 3), 5);

        // Caster with high stat: PB 4, CHA 20 (+5)
        assert_eq!(spell_save_dc(4, 5), 17);
        assert_eq!(spell_attack_bonus(4, 5), 9);

        // Negative casting mod (e.g. cursed or dumped stat)
        assert_eq!(spell_save_dc(2, -1), 9);
        assert_eq!(spell_attack_bonus(2, -1), 1);
    }

    #[test]
    fn test_calculate_armor_class() {
        // 1. Unarmored: 10 + DEX
        assert_eq!(calculate_armor_class(None, None, 0, 3), (13, "unarmored"));
        assert_eq!(calculate_armor_class(None, None, 0, -1), (9, "unarmored"));
        // Unarmored with shield (+2)
        assert_eq!(calculate_armor_class(None, None, 2, 2), (14, "unarmored"));

        // 2. Light Armor (e.g. Leather AC 11, Studded Leather AC 12): adds full DEX
        assert_eq!(
            calculate_armor_class(Some(ArmorCategory::Light), Some(11), 0, 3),
            (14, "armor")
        );
        assert_eq!(
            calculate_armor_class(Some(ArmorCategory::Light), Some(12), 2, 4),
            (18, "armor")
        );
        // Light armor with negative DEX
        assert_eq!(
            calculate_armor_class(Some(ArmorCategory::Light), Some(11), 0, -2),
            (9, "armor")
        );

        // 3. Medium Armor (e.g. Chain Shirt 13, Breastplate 14, Half Plate 15):
        // adds DEX capped at +2, negative DEX subtracts
        assert_eq!(
            calculate_armor_class(Some(ArmorCategory::Medium), Some(14), 0, 3),
            (16, "armor") // 14 + min(3, 2) = 16
        );
        assert_eq!(
            calculate_armor_class(Some(ArmorCategory::Medium), Some(14), 0, 1),
            (15, "armor") // 14 + min(1, 2) = 15
        );
        assert_eq!(
            calculate_armor_class(Some(ArmorCategory::Medium), Some(14), 2, 2),
            (18, "armor") // 14 + 2 + 2 = 18 (Breastplate + DEX 14 + Shield)
        );
        assert_eq!(
            calculate_armor_class(Some(ArmorCategory::Medium), Some(15), 0, -1),
            (14, "armor") // 15 + min(-1, 2) = 14 (Half Plate + negative DEX)
        );

        // 4. Heavy Armor (e.g. Plate AC 18): ignores DEX
        assert_eq!(
            calculate_armor_class(Some(ArmorCategory::Heavy), Some(18), 0, 4),
            (18, "armor")
        );
        assert_eq!(
            calculate_armor_class(Some(ArmorCategory::Heavy), Some(18), 0, -2),
            (18, "armor")
        );
        // Heavy armor with shield (+2)
        assert_eq!(
            calculate_armor_class(Some(ArmorCategory::Heavy), Some(18), 2, 0),
            (20, "armor")
        );
    }

    #[test]
    fn test_parse_armor_category_and_is_shield() {
        assert_eq!(parse_armor_category("LA"), Some(ArmorCategory::Light));
        assert_eq!(parse_armor_category("LA|XPHB"), Some(ArmorCategory::Light));
        assert_eq!(parse_armor_category("MA"), Some(ArmorCategory::Medium));
        assert_eq!(parse_armor_category("MA|XPHB"), Some(ArmorCategory::Medium));
        assert_eq!(parse_armor_category("HA"), Some(ArmorCategory::Heavy));
        assert_eq!(parse_armor_category("HA|XPHB"), Some(ArmorCategory::Heavy));
        assert_eq!(parse_armor_category("S"), None);
        assert_eq!(parse_armor_category("S|XPHB"), None);
        assert_eq!(parse_armor_category("W"), None);

        assert!(is_shield("S"));
        assert!(is_shield("S|XPHB"));
        assert!(!is_shield("LA"));
        assert!(!is_shield("MA"));
    }

    #[test]
    fn test_life_status_branches() {
        assert_eq!(life_status(10, 0, 0), LifeStatus::Conscious);
        assert_eq!(life_status(1, 2, 2), LifeStatus::Conscious);
        assert_eq!(life_status(0, 0, 0), LifeStatus::Dying);
        assert_eq!(life_status(0, 2, 1), LifeStatus::Dying);
        assert_eq!(life_status(0, 3, 0), LifeStatus::Stable);
        assert_eq!(life_status(0, 3, 2), LifeStatus::Stable);
        // Dead takes precedence over stable
        assert_eq!(life_status(0, 0, 3), LifeStatus::Dead);
        assert_eq!(life_status(0, 3, 3), LifeStatus::Dead);
        assert_eq!(life_status(0, 1, 4), LifeStatus::Dead);
    }

    #[test]
    fn test_apply_damage_hand_verifications() {
        // 1. Temp HP fully absorbs damage
        let state1 = CombatState {
            max_hp: 20,
            current_hp: 15,
            temp_hp: 10,
            death_save_successes: 0,
            death_save_failures: 0,
        };
        let (res1, summary1) = apply_damage(state1, 6, false);
        assert_eq!(res1.current_hp, 15);
        assert_eq!(res1.temp_hp, 4);
        assert_eq!(summary1.absorbed_by_temp_hp, 6);
        assert_eq!(summary1.hp_lost, 0);
        assert!(!summary1.instant_death);

        // 2. Temp HP partially absorbs, remainder hits HP
        let (res2, summary2) = apply_damage(state1, 14, false);
        assert_eq!(res2.current_hp, 11); // 15 - (14 - 10) = 11
        assert_eq!(res2.temp_hp, 0);
        assert_eq!(summary2.absorbed_by_temp_hp, 10);
        assert_eq!(summary2.hp_lost, 4);

        // 3. Dropping to 0 HP resets death save successes/failures
        let state_prior = CombatState {
            max_hp: 20,
            current_hp: 5,
            temp_hp: 0,
            death_save_successes: 2,
            death_save_failures: 1,
        };
        let (res3, summary3) = apply_damage(state_prior, 7, false);
        assert_eq!(res3.current_hp, 0);
        assert_eq!(res3.death_save_successes, 0);
        assert_eq!(res3.death_save_failures, 0);
        assert_eq!(summary3.hp_lost, 5);
        assert!(!summary3.instant_death);

        // 4. Instant Death on massive damage: remainder >= max_hp
        // HP = 6, max_hp = 12, damage = 18 -> remainder = 12 >= 12 -> instant death!
        let state_instant = CombatState {
            max_hp: 12,
            current_hp: 6,
            temp_hp: 0,
            death_save_successes: 0,
            death_save_failures: 0,
        };
        let (res4, summary4) = apply_damage(state_instant, 18, false);
        assert_eq!(res4.current_hp, 0);
        assert_eq!(res4.death_save_failures, 3);
        assert!(summary4.instant_death);

        // 5. Damage while at 0 HP adds 1 failure
        let state_zero = CombatState {
            max_hp: 20,
            current_hp: 0,
            temp_hp: 0,
            death_save_successes: 1,
            death_save_failures: 1,
        };
        let (res5, summary5) = apply_damage(state_zero, 5, false);
        assert_eq!(res5.death_save_failures, 2);
        assert_eq!(res5.death_save_successes, 0); // loses successes
        assert_eq!(summary5.death_save_failures_added, 1);
        assert!(!summary5.instant_death);

        // 6. Critical damage while at 0 HP adds 2 failures
        let (res6, summary6) = apply_damage(state_zero, 5, true);
        assert_eq!(res6.death_save_failures, 3);
        assert_eq!(summary6.death_save_failures_added, 2);
        assert_eq!(
            life_status(
                res6.current_hp,
                res6.death_save_successes,
                res6.death_save_failures
            ),
            LifeStatus::Dead
        );

        // 7. Damage while at 0 HP >= max_hp causes instant death
        let (res7, summary7) = apply_damage(state_zero, 20, false);
        assert_eq!(res7.death_save_failures, 3);
        assert!(summary7.instant_death);

        // 8. Stable creature taking damage loses stable status
        let state_stable = CombatState {
            max_hp: 20,
            current_hp: 0,
            temp_hp: 0,
            death_save_successes: 3,
            death_save_failures: 0,
        };
        let (res8, _) = apply_damage(state_stable, 3, false);
        assert_eq!(res8.death_save_successes, 0);
        assert_eq!(res8.death_save_failures, 1);
        assert_eq!(
            life_status(
                res8.current_hp,
                res8.death_save_successes,
                res8.death_save_failures
            ),
            LifeStatus::Dying
        );
    }

    #[test]
    fn test_apply_heal_hand_verifications() {
        // Clamping to max_hp
        let state1 = CombatState {
            max_hp: 20,
            current_hp: 15,
            temp_hp: 0,
            death_save_successes: 0,
            death_save_failures: 0,
        };
        let (res1, summary1) = apply_heal(state1, 10);
        assert_eq!(res1.current_hp, 20);
        assert_eq!(summary1.healed, 5);
        assert!(!summary1.revived);

        // Healing from 0 HP revives and resets death saves
        let state_dead = CombatState {
            max_hp: 20,
            current_hp: 0,
            temp_hp: 0,
            death_save_successes: 2,
            death_save_failures: 3,
        };
        let (res2, summary2) = apply_heal(state_dead, 8);
        assert_eq!(res2.current_hp, 8);
        assert_eq!(res2.death_save_successes, 0);
        assert_eq!(res2.death_save_failures, 0);
        assert_eq!(summary2.healed, 8);
        assert!(summary2.revived);
    }

    #[test]
    fn test_apply_temp_hp_hand_verifications() {
        let state = CombatState {
            max_hp: 20,
            current_hp: 15,
            temp_hp: 10,
            death_save_successes: 0,
            death_save_failures: 0,
        };
        // Lower amount without replace: keeps 10
        let (res1, sum1) = apply_temp_hp(state, 6, false);
        assert_eq!(res1.temp_hp, 10);
        assert_eq!(sum1.current, 10);
        assert!(!sum1.replaced);

        // Higher amount without replace: takes 12
        let (res2, sum2) = apply_temp_hp(state, 12, false);
        assert_eq!(res2.temp_hp, 12);
        assert_eq!(sum2.current, 12);
        assert!(sum2.replaced);

        // Lower amount WITH replace: overwrites to 6
        let (res3, sum3) = apply_temp_hp(state, 6, true);
        assert_eq!(res3.temp_hp, 6);
        assert_eq!(sum3.current, 6);
        assert!(sum3.replaced);
    }

    #[test]
    fn test_apply_death_save_hand_verifications() {
        let base_state = CombatState {
            max_hp: 20,
            current_hp: 0,
            temp_hp: 0,
            death_save_successes: 0,
            death_save_failures: 0,
        };

        // Roll 1: critical failure (+2 failures)
        let (res1, sum1) = apply_death_save(base_state, 1);
        assert_eq!(res1.death_save_failures, 2);
        assert_eq!(res1.death_save_successes, 0);
        assert_eq!(sum1.outcome, DeathSaveOutcome::CriticalFailure);
        assert!(!sum1.died);

        // Roll 9: failure (+1 failure)
        let (res9, sum9) = apply_death_save(base_state, 9);
        assert_eq!(res9.death_save_failures, 1);
        assert_eq!(sum9.outcome, DeathSaveOutcome::Failure);

        // Roll 10: success (+1 success)
        let (res10, sum10) = apply_death_save(base_state, 10);
        assert_eq!(res10.death_save_successes, 1);
        assert_eq!(sum10.outcome, DeathSaveOutcome::Success);

        // Roll 19: success
        let (res19, sum19) = apply_death_save(base_state, 19);
        assert_eq!(res19.death_save_successes, 1);
        assert_eq!(sum19.outcome, DeathSaveOutcome::Success);

        // Roll 20: regains 1 HP, resets counts
        let state_prior = CombatState {
            max_hp: 20,
            current_hp: 0,
            temp_hp: 0,
            death_save_successes: 2,
            death_save_failures: 2,
        };
        let (res20, sum20) = apply_death_save(state_prior, 20);
        assert_eq!(res20.current_hp, 1);
        assert_eq!(res20.death_save_successes, 0);
        assert_eq!(res20.death_save_failures, 0);
        assert_eq!(sum20.outcome, DeathSaveOutcome::CriticalSuccess);

        // 3rd success becomes stable
        let state_2succ = CombatState {
            death_save_successes: 2,
            ..base_state
        };
        let (res_stab, sum_stab) = apply_death_save(state_2succ, 15);
        assert_eq!(res_stab.death_save_successes, 3);
        assert!(sum_stab.became_stable);
        assert_eq!(
            life_status(
                res_stab.current_hp,
                res_stab.death_save_successes,
                res_stab.death_save_failures
            ),
            LifeStatus::Stable
        );

        // 3rd failure dies
        let state_2fail = CombatState {
            death_save_failures: 2,
            ..base_state
        };
        let (res_die, sum_die) = apply_death_save(state_2fail, 8);
        assert_eq!(res_die.death_save_failures, 3);
        assert!(sum_die.died);
        assert_eq!(
            life_status(
                res_die.current_hp,
                res_die.death_save_successes,
                res_die.death_save_failures
            ),
            LifeStatus::Dead
        );
    }

    #[test]
    fn test_fixed_hp_per_level_matches_xphb_table() {
        // XPHB Ch 2 "Fixed Hit Points by Class" table:
        // Sorcerer / Wizard: d6 -> 4
        assert_eq!(fixed_hp_per_level(6), 4);
        // Bard / Cleric / Druid / Monk / Rogue / Warlock: d8 -> 5
        assert_eq!(fixed_hp_per_level(8), 5);
        // Fighter / Paladin / Ranger: d10 -> 6
        assert_eq!(fixed_hp_per_level(10), 6);
        // Barbarian: d12 -> 7
        assert_eq!(fixed_hp_per_level(12), 7);
    }

    #[test]
    fn test_multiclass_prerequisites_all_branches() {
        // Fighter (OR: str 13 or dex 13)
        let fighter_req = MulticlassRequirement {
            class_name: "Fighter".into(),
            alternatives: vec![vec![("str".into(), 13)], vec![("dex".into(), 13)]],
        };

        // STR 13, DEX 10 -> pass
        let s1 = AbilityScores {
            str: 13,
            dex: 10,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
        };
        assert_eq!(check_multiclass_prerequisite(&s1, &fighter_req), Ok(()));

        // STR 10, DEX 13 -> pass
        let s2 = AbilityScores {
            str: 10,
            dex: 13,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
        };
        assert_eq!(check_multiclass_prerequisite(&s2, &fighter_req), Ok(()));

        // STR 12, DEX 12 -> fail
        let s3 = AbilityScores {
            str: 12,
            dex: 12,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
        };
        assert_eq!(
            check_multiclass_prerequisite(&s3, &fighter_req),
            Err("Fighter requires Strength 13 or Dexterity 13".into())
        );

        // Monk (AND: dex 13 and wis 13)
        let monk_req = MulticlassRequirement {
            class_name: "Monk".into(),
            alternatives: vec![vec![("dex".into(), 13), ("wis".into(), 13)]],
        };

        // DEX 13, WIS 12 -> fail
        let s4 = AbilityScores {
            str: 10,
            dex: 13,
            con: 10,
            int: 10,
            wis: 12,
            cha: 10,
        };
        assert_eq!(
            check_multiclass_prerequisite(&s4, &monk_req),
            Err("Monk requires Dexterity 13 and Wisdom 13".into())
        );

        // DEX 13, WIS 13 -> pass
        let s5 = AbilityScores {
            str: 10,
            dex: 13,
            con: 10,
            int: 10,
            wis: 13,
            cha: 10,
        };
        assert_eq!(check_multiclass_prerequisite(&s5, &monk_req), Ok(()));

        // Empty requirements -> pass
        let empty_req = MulticlassRequirement {
            class_name: "Mystic".into(),
            alternatives: vec![],
        };
        assert_eq!(check_multiclass_prerequisite(&s3, &empty_req), Ok(()));
    }

    #[test]
    fn test_parse_multiclass_requirement_shapes() {
        use serde_json::json;

        // Shape 1: legacy {"requirements": {"str": 13}}
        let req1 = parse_multiclass_requirement(
            "Barbarian",
            Some(&json!({"requirements": {"str": 13}})),
            None,
        );
        assert_eq!(req1.alternatives, vec![vec![("str".to_string(), 13)]]);

        // Shape 2: legacy {"requirements": {"or": [{"dex": 13, "str": 13}]}}
        // Every key inside every object of the "or" array is its own alternative,
        // so a single object holding two keys still means "Dex 13 OR Str 13"
        // (PHB 2014 Fighter: "Strength 13 or Dexterity 13").
        let req2 = parse_multiclass_requirement(
            "Fighter",
            Some(&json!({"requirements": {"or": [{"dex": 13, "str": 13}]}})),
            None,
        );
        assert_eq!(
            req2.alternatives,
            vec![vec![("str".to_string(), 13)], vec![("dex".to_string(), 13)]]
        );

        // Shape 2b: the exact JSON shape stored for Fighter in the dev database.
        let req2b = parse_multiclass_requirement(
            "Fighter",
            Some(&json!({
                "requirements": {"or": [{"dex": 13, "str": 13}]},
                "proficienciesGained": {"armor": ["light"]}
            })),
            None,
        );
        assert_eq!(
            req2b.alternatives,
            vec![vec![("str".to_string(), 13)], vec![("dex".to_string(), 13)]]
        );

        // Shape 2c: two separate objects in the "or" array stay two alternatives.
        let req2c = parse_multiclass_requirement(
            "Fighter",
            Some(&json!({"requirements": {"or": [{"str": 13}, {"dex": 13}]}})),
            None,
        );
        assert_eq!(
            req2c.alternatives,
            vec![vec![("str".to_string(), 13)], vec![("dex".to_string(), 13)]]
        );

        // Shape 3: 2024 primary_ability_groups [["dex", "wis"]]
        let req3 = parse_multiclass_requirement(
            "Monk",
            Some(&json!({"proficienciesGained": {"armor": ["light"]}})),
            Some(&json!([["dex", "wis"]])),
        );
        assert_eq!(
            req3.alternatives,
            vec![vec![("dex".to_string(), 13), ("wis".to_string(), 13)]]
        );

        // Shape 4: invalid / unknown shapes -> empty alternatives
        let req4 = parse_multiclass_requirement("Unknown", Some(&json!({"invalid": true})), None);
        assert!(req4.alternatives.is_empty());
    }

    // ── Spell slot rules ──────────────────────────────────────────────────────

    #[test]
    fn test_multiclass_spell_slots_table_samples() {
        // Values copied from the "Multiclass Spellcaster: Spell Slots per Spell
        // Level" table in adventure_sheet_json/data/book/book-xphb.json
        // (Chapter 2, Multiclassing > Class Features > Spellcasting, id 113).
        assert_eq!(
            multiclass_slots(1).unwrap(),
            vec![2, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            multiclass_slots(5).unwrap(),
            vec![4, 3, 2, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            multiclass_slots(11).unwrap(),
            vec![4, 3, 3, 3, 2, 1, 0, 0, 0]
        );
        assert_eq!(
            multiclass_slots(20).unwrap(),
            vec![4, 3, 3, 3, 3, 2, 2, 1, 1]
        );

        // Out of range
        assert!(multiclass_slots(0).is_none());
        assert!(multiclass_slots(21).is_none());
    }

    #[test]
    fn test_caster_level_contribution_rounding() {
        // XPHB: Paladin and Ranger levels count half, rounded up.
        assert_eq!(caster_level_contribution(CasterProgression::Half, 1), 1);
        assert_eq!(caster_level_contribution(CasterProgression::Half, 2), 1);
        assert_eq!(caster_level_contribution(CasterProgression::Half, 3), 2);
        assert_eq!(caster_level_contribution(CasterProgression::Half, 4), 2);
        assert_eq!(caster_level_contribution(CasterProgression::Half, 5), 3);

        // Full casters count every level
        assert_eq!(caster_level_contribution(CasterProgression::Full, 5), 5);

        // Third casters count a third of their levels, rounded down.
        assert_eq!(caster_level_contribution(CasterProgression::Third, 1), 0);
        assert_eq!(caster_level_contribution(CasterProgression::Third, 2), 0);
        assert_eq!(caster_level_contribution(CasterProgression::Third, 3), 1);
        assert_eq!(caster_level_contribution(CasterProgression::Third, 4), 1);
        assert_eq!(caster_level_contribution(CasterProgression::Third, 5), 1);
        assert_eq!(caster_level_contribution(CasterProgression::Third, 6), 2);

        // Pact Magic classes contribute nothing to the combined caster level
        assert_eq!(caster_level_contribution(CasterProgression::Pact, 10), 0);
    }

    #[test]
    fn test_caster_progression_label_mapping() {
        assert_eq!(
            caster_progression_from_label(Some("full")),
            Some(CasterProgression::Full)
        );
        assert_eq!(
            caster_progression_from_label(Some("1/2")),
            Some(CasterProgression::Half)
        );
        assert_eq!(
            caster_progression_from_label(Some("pact")),
            Some(CasterProgression::Pact)
        );
        // The "artificer" label carries no usable multiclass weight on its own.
        assert_eq!(caster_progression_from_label(Some("artificer")), None);
        assert_eq!(caster_progression_from_label(None), None);
        assert_eq!(caster_progression_from_label(Some("")), None);
    }

    #[test]
    fn test_caster_progression_for_class_resolves_artificer_label() {
        // The XPHB Paladin and Ranger are half casters: book-xphb.json
        // Chapter 2, Multiclassing > Class Features > Spellcasting > Spell Slots
        // (id 116).
        assert_eq!(
            caster_progression_for_class(Some("artificer"), "Paladin"),
            Some(CasterProgression::Half)
        );
        assert_eq!(
            caster_progression_for_class(Some("artificer"), "Ranger"),
            Some(CasterProgression::Half)
        );
        // The Artificer has no multiclass spell slot rule in this repo's data.
        assert_eq!(
            caster_progression_for_class(Some("artificer"), "Artificer"),
            None
        );
        assert_eq!(
            caster_progression_for_class(Some("artificer"), "Spellcaster Sidekick"),
            None
        );
        // Other labels do not depend on the class name.
        assert_eq!(
            caster_progression_for_class(Some("full"), "Wizard"),
            Some(CasterProgression::Full)
        );
        assert_eq!(
            caster_progression_for_class(Some("1/2"), "Paladin"),
            Some(CasterProgression::Half)
        );
        assert_eq!(
            caster_progression_for_class(Some("pact"), "Warlock"),
            Some(CasterProgression::Pact)
        );
    }

    #[test]
    fn test_half_caster_rounding_by_source() {
        // PHB 2014, Multiclassing > Class Features > Spellcasting > Spell Slots
        // (id 0ff): rounded down.
        assert_eq!(
            half_caster_rounding_from_source(Some("PHB")),
            HalfCasterRounding::RoundDown
        );
        // XPHB 2024, same section (id 116): rounded up.
        assert_eq!(
            half_caster_rounding_from_source(Some("XPHB")),
            HalfCasterRounding::RoundUp
        );
        assert_eq!(
            half_caster_rounding_from_source(None),
            HalfCasterRounding::RoundUp
        );
    }

    #[test]
    fn test_caster_level_contribution_with_rounding() {
        // 2024 rounds up: 1 -> 1, 2 -> 1, 3 -> 2, 4 -> 2, 5 -> 3
        assert_eq!(
            caster_level_contribution_with_rounding(
                CasterProgression::Half,
                1,
                HalfCasterRounding::RoundUp
            ),
            1
        );
        assert_eq!(
            caster_level_contribution_with_rounding(
                CasterProgression::Half,
                3,
                HalfCasterRounding::RoundUp
            ),
            2
        );
        assert_eq!(
            caster_level_contribution_with_rounding(
                CasterProgression::Half,
                5,
                HalfCasterRounding::RoundUp
            ),
            3
        );
        // 2014 rounds down: 1 -> 0, 2 -> 1, 3 -> 1, 4 -> 2, 5 -> 2
        assert_eq!(
            caster_level_contribution_with_rounding(
                CasterProgression::Half,
                1,
                HalfCasterRounding::RoundDown
            ),
            0
        );
        assert_eq!(
            caster_level_contribution_with_rounding(
                CasterProgression::Half,
                3,
                HalfCasterRounding::RoundDown
            ),
            1
        );
        assert_eq!(
            caster_level_contribution_with_rounding(
                CasterProgression::Half,
                5,
                HalfCasterRounding::RoundDown
            ),
            2
        );
    }

    #[test]
    fn test_single_class_slots_uses_class_level_index() {
        // Wizard (XPHB) rowsSpellProgression, from the dev database:
        // level 1 -> [2,0,0,0,0,0,0,0,0], level 3 -> [4,2,0,0,0,0,0,0,0]
        let wizard: Vec<Vec<i32>> = vec![
            vec![2, 0, 0, 0, 0, 0, 0, 0, 0],
            vec![3, 0, 0, 0, 0, 0, 0, 0, 0],
            vec![4, 2, 0, 0, 0, 0, 0, 0, 0],
        ];
        assert_eq!(
            single_class_slots(&wizard, 1),
            vec![2, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            single_class_slots(&wizard, 3),
            vec![4, 2, 0, 0, 0, 0, 0, 0, 0]
        );
        // Level beyond the table -> no slots
        assert_eq!(single_class_slots(&wizard, 9), vec![0; 9]);
        // Level below 1 -> no slots
        assert_eq!(single_class_slots(&wizard, 0), vec![0; 9]);
    }

    #[test]
    fn test_pact_magic_slots_from_warlock_class_table() {
        // Warlock (XPHB) class table rows, columns
        // [Invocations, Cantrips, Prepared Spells, Spell Slots, Slot Level],
        // copied from adventure_sheet_json/data/class/class-warlock.json.
        let rows: Vec<serde_json::Value> = vec![
            serde_json::json!([1, 2, 2, 1, 1]),
            serde_json::json!([3, 2, 3, 2, 1]),
            serde_json::json!([3, 2, 4, 2, 2]),
            serde_json::json!([3, 3, 5, 2, 2]),
            serde_json::json!([5, 3, 6, 2, 3]),
            serde_json::json!([5, 3, 7, 2, 3]),
            serde_json::json!([6, 3, 8, 2, 4]),
            serde_json::json!([6, 3, 9, 2, 4]),
            serde_json::json!([7, 3, 10, 2, 5]),
            serde_json::json!([7, 4, 10, 2, 5]),
            serde_json::json!([7, 4, 11, 3, 5]),
            serde_json::json!([8, 4, 11, 3, 5]),
            serde_json::json!([8, 4, 12, 3, 5]),
            serde_json::json!([8, 4, 12, 3, 5]),
            serde_json::json!([9, 4, 13, 3, 5]),
            serde_json::json!([9, 4, 13, 3, 5]),
            serde_json::json!([9, 4, 14, 4, 5]),
            serde_json::json!([10, 4, 14, 4, 5]),
            serde_json::json!([10, 4, 15, 4, 5]),
            serde_json::json!([10, 4, 15, 4, 5]),
        ];
        let class_table = vec![serde_json::json!({ "rows": rows })];

        // level 1: 1 slot of slot level 1
        assert_eq!(pact_magic_slots(&class_table, 1), Some((1, 1)));
        // level 2: 2 slots of slot level 1
        assert_eq!(pact_magic_slots(&class_table, 2), Some((2, 1)));
        // level 3: 2 slots of slot level 2
        assert_eq!(pact_magic_slots(&class_table, 3), Some((2, 2)));
        // level 11: 3 slots of slot level 5
        assert_eq!(pact_magic_slots(&class_table, 11), Some((3, 5)));
        // level 17: 4 slots of slot level 5
        assert_eq!(pact_magic_slots(&class_table, 17), Some((4, 5)));

        // Out of range
        assert_eq!(pact_magic_slots(&class_table, 0), None);
        assert_eq!(pact_magic_slots(&class_table, 21), None);
    }

    #[test]
    fn test_max_hp_bonus() {
        let empty = HpBonusSources::default();
        assert_eq!(max_hp_bonus(&empty), 0);

        let tough = HpBonusSources {
            total_level: 5,
            tough: true,
            ..Default::default()
        };
        assert_eq!(max_hp_bonus(&tough), 10);

        let all = HpBonusSources {
            total_level: 5,
            tough: true,
            boon_of_fortitude: true,
            dwarven: true,
            draconic_sorcerer_level: 3,
        };
        assert_eq!(max_hp_bonus(&all), 10 + 40 + 5 + 3);
    }

    #[test]
    fn test_capstone_scores_and_capped_increase() {
        let barb_phb = capstone_scores("Barbarian", "PHB").unwrap();
        assert_eq!(barb_phb.first, "str");
        assert_eq!(barb_phb.second, "con");
        assert_eq!(barb_phb.amount, 4);
        assert_eq!(barb_phb.cap, 24);

        let barb_xphb = capstone_scores("Barbarian", "XPHB").unwrap();
        assert_eq!(barb_xphb.cap, 25);

        let monk_xphb = capstone_scores("Monk", "XPHB").unwrap();
        assert_eq!(monk_xphb.first, "dex");
        assert_eq!(monk_xphb.second, "wis");
        assert_eq!(monk_xphb.cap, 25);

        assert!(capstone_scores("Monk", "PHB").is_none());
        assert!(capstone_scores("Fighter", "XPHB").is_none());

        assert_eq!(capped_increase(20, 4, 25), 4);
        assert_eq!(capped_increase(23, 4, 25), 2);
        assert_eq!(capped_increase(25, 4, 25), 0);
        assert_eq!(capped_increase(27, 4, 25), 0);
    }
}
