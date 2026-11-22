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
}
