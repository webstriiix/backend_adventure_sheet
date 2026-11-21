/// Calculates ability modifier according to D&D 2024 (XPHB) rules:
/// Floor division of `(score - 10) / 2`.
///
/// In Rust integer arithmetic, `(score - 10).div_euclid(2)` rounds towards negative infinity,
/// ensuring that odd scores below 10 calculate correctly (e.g., 9 -> -1, 7 -> -2, 1 -> -5).
#[inline]
pub fn ability_modifier(score: i32) -> i32 {
    (score - 10).div_euclid(2)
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
}
