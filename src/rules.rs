use rand::RngCore;
use std::collections::BTreeMap;

/// Calculates ability modifier according to D&D 2024 (XPHB) rules:
/// Floor division of `(score - 10) / 2`.
///
/// In Rust integer arithmetic, `(score - 10).div_euclid(2)` rounds towards negative infinity,
/// ensuring that odd scores below 10 calculate correctly (e.g., 9 -> -1, 7 -> -2, 1 -> -5).
#[inline]
pub fn ability_modifier(score: i32) -> i32 {
    (score - 10).div_euclid(2)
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
}
