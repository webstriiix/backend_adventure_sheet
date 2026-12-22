// Preserve nested conditionals for parsing feature references
#![allow(clippy::collapsible_if)]

use serde_json::Value;
use sqlx::PgPool;

pub async fn upsert_source(pool: &PgPool, slug: &str, is_homebrew: bool) -> anyhow::Result<()> {
    sqlx::query!(
        r#"
        INSERT INTO sources (slug, full_name, is_homebrew)
        VALUES ($1, $1, $2)
        ON CONFLICT (slug) DO NOTHING
        "#,
        slug,
        is_homebrew,
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_source_id(pool: &PgPool, slug: &str) -> anyhow::Result<i32> {
    let row = sqlx::query!("SELECT id FROM sources WHERE slug = $1", slug)
        .fetch_one(pool)
        .await?;
    Ok(row.id)
}

pub async fn get_class_id(pool: &PgPool, name: &str, source_slug: &str) -> anyhow::Result<i32> {
    let row = sqlx::query!(
        "SELECT c.id FROM classes c JOIN sources s ON s.id=c.source_id WHERE c.name=$1 AND s.slug=$2",
        name,
        source_slug
    )
    .fetch_one(pool)
    .await?;
    Ok(row.id)
}

pub async fn get_subclass_id(
    pool: &PgPool,
    short_name: &str,
    source_slug: &str,
    class_id: i32,
) -> anyhow::Result<i32> {
    let row = sqlx::query!(
        r#"
        SELECT sc.id FROM subclasses sc
        JOIN sources s ON s.id = sc.source_id
        WHERE sc.short_name = $1 AND s.slug = $2 AND sc.class_id = $3
        "#,
        short_name,
        source_slug,
        class_id,
    )
    .fetch_one(pool)
    .await?;
    Ok(row.id)
}

pub async fn get_race_id(pool: &PgPool, name: &str, source_slug: &str) -> anyhow::Result<i32> {
    let row = sqlx::query!(
        "SELECT r.id FROM races r JOIN sources s ON s.id=r.source_id WHERE r.name=$1 AND s.slug=$2",
        name,
        source_slug
    )
    .fetch_one(pool)
    .await?;
    Ok(row.id)
}

pub async fn get_spell_id(pool: &PgPool, name: &str, source_slug: &str) -> anyhow::Result<i32> {
    let row = sqlx::query!(
        "SELECT sp.id FROM spells sp JOIN sources s ON s.id=sp.source_id WHERE sp.name=$1 AND s.slug=$2",
        name,
        source_slug
    )
    .fetch_one(pool)
    .await?;
    Ok(row.id)
}

/// Extract and normalize subclass spell slots progression into a 20-element array.
/// Levels before startLevel (e.g., levels 1-2 when startLevel is 3) or levels with no slots
/// are filled with `[0, 0, 0, 0]`.
pub fn extract_subclass_spell_slots(subclass_table_groups: &Value) -> Value {
    if let Some(groups) = subclass_table_groups.as_array() {
        for group in groups {
            if let Some(rows) = group.get("rowsSpellProgression").and_then(|r| r.as_array()) {
                let start_level = group
                    .get("startLevel")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(1) as usize;
                let mut full_table: Vec<Vec<i32>> = Vec::with_capacity(20);

                // Levels 1 up to start_level - 1 have 0 slots
                for _ in 1..start_level {
                    full_table.push(vec![0, 0, 0, 0]);
                }

                for row in rows {
                    if full_table.len() >= 20 {
                        break;
                    }
                    let slots: Vec<i32> = row
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_i64().map(|n| n as i32))
                                .collect()
                        })
                        .unwrap_or_else(|| vec![0, 0, 0, 0]);
                    full_table.push(slots);
                }

                // If rows didn't cover up to 20, pad with 0s
                while full_table.len() < 20 {
                    full_table.push(vec![0, 0, 0, 0]);
                }

                return serde_json::to_value(full_table).unwrap_or(Value::Null);
            }
        }
    }
    Value::Null
}

fn extract_spell_slots(class_table_groups: &Value) -> Value {
    if let Some(groups) = class_table_groups.as_array() {
        for group in groups {
            if let Some(rows) = group.get("rowsSpellProgression") {
                return rows.clone();
            }
        }
    }
    Value::Null
}

/// Extract ASI/Feat levels from classFeatures entries like "Ability Score Improvement|Class|Source|4",
/// filtered to entries matching `class_source` (case-insensitive) when a feature source is present.
fn extract_asi_levels(class_features: &Value, class_source: &str) -> Vec<i32> {
    let mut levels = Vec::new();
    if let Some(arr) = class_features.as_array() {
        for entry in arr {
            let feature_ref = match entry {
                Value::String(s) => Some(s.as_str()),
                Value::Object(obj) => obj.get("classFeature").and_then(|v| v.as_str()),
                _ => None,
            };
            if let Some(s) = feature_ref {
                if s.starts_with("Ability Score Improvement") {
                    // Format: "Ability Score Improvement|Class|Source|Level" or
                    //        "Ability Score Improvement|Class|Source|Level|Source2|Level2"
                    let parts: Vec<&str> = s.split('|').collect();
                    let ref_source = parts.get(2).copied().unwrap_or("");
                    if !ref_source.is_empty() && !ref_source.eq_ignore_ascii_case(class_source) {
                        continue;
                    }
                    if let Some(level_str) = parts.get(3) {
                        if let Ok(level) = level_str.parse::<i32>() {
                            levels.push(level);
                        }
                    }
                }
            }
        }
    }
    levels.sort();
    levels.dedup();
    levels
}

const STANDARD_ABILITY_ORDER: [&str; 6] = ["str", "dex", "con", "int", "wis", "cha"];

fn ability_rank(ab: &str) -> usize {
    STANDARD_ABILITY_ORDER
        .iter()
        .position(|&a| a == ab)
        .unwrap_or(usize::MAX)
}

/// Extract primary abilities from `primaryAbility` JSON.
/// Preserves all mentioned abilities across objects without duplicates, sorted by standard ability order within each object.
pub fn extract_primary_ability(value: &Value) -> Vec<String> {
    let Some(arr) = value.as_array() else {
        return Vec::new();
    };

    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for item in arr {
        if let Some(s) = item.as_str() {
            let lower = s.to_lowercase();
            if seen.insert(lower.clone()) {
                result.push(lower);
            }
        } else if let Some(obj) = item.as_object() {
            let mut obj_abilities: Vec<String> = obj
                .iter()
                .filter_map(|(k, v)| {
                    if v.as_bool() == Some(true) {
                        Some(k.to_lowercase())
                    } else {
                        None
                    }
                })
                .collect();
            obj_abilities.sort_by_key(|a| ability_rank(a));
            for lower in obj_abilities {
                if seen.insert(lower.clone()) {
                    result.push(lower);
                }
            }
        }
    }

    result
}

/// Extract primary ability groups from `primaryAbility` JSON.
/// Format: array of arrays of lowercase ability names.
/// Each inner array represents a requirement where ALL abilities in it are required.
/// Meeting ANY inner array satisfies the class requirement.
/// Example:
/// Fighter: `[{"str": true}, {"dex": true}]` -> `Some(json!([["str"], ["dex"]]))`
/// Monk: `[{"dex": true, "wis": true}]` -> `Some(json!([["dex", "wis"]]))`
/// Paladin: `[{"str": true, "cha": true}]` -> `Some(json!([["str", "cha"]]))`
/// Returns None if value is null, not an array, or empty.
pub fn extract_primary_ability_groups(value: &Value) -> Option<Value> {
    let arr = value.as_array()?;
    let mut groups: Vec<Vec<String>> = Vec::new();

    for item in arr {
        let mut group: Vec<String> = Vec::new();
        if let Some(s) = item.as_str() {
            group.push(s.to_lowercase());
        } else if let Some(obj) = item.as_object() {
            for (key, val) in obj {
                if val.as_bool() == Some(true) {
                    group.push(key.to_lowercase());
                }
            }
            group.sort_by_key(|a| ability_rank(a));
        }
        if !group.is_empty() {
            groups.push(group);
        }
    }

    if groups.is_empty() {
        None
    } else {
        Some(serde_json::to_value(groups).unwrap_or(Value::Null))
    }
}

fn int_array(value: &Value) -> Vec<i32> {
    value
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_i64().map(|n| n as i32))
                .collect()
        })
        .unwrap_or_default()
}

pub async fn upsert_class(pool: &PgPool, cls: &Value, source_id: i32) -> anyhow::Result<i32> {
    let name = cls["name"].as_str().unwrap_or("");
    let class_source = cls["source"].as_str().unwrap_or("");
    let asi_levels = extract_asi_levels(&cls["classFeatures"], class_source);

    let hit_die = cls["hd"]["faces"].as_i64().unwrap_or(-1) as i32;
    let spellcasting_ability = cls["spellcastingAbility"].as_str();
    let caster_progression = cls["casterProgression"].as_str();
    let edition = cls["edition"].as_str();
    let spell_slots = extract_spell_slots(&cls["classTableGroups"]);
    let additional_spells = cls.get("additionalSpells");

    // XPHB / 2024 fields
    let primary_ability = extract_primary_ability(&cls["primaryAbility"]);
    let primary_ability_groups = extract_primary_ability_groups(&cls["primaryAbility"]);
    let prepared_spells_progression = int_array(&cls["preparedSpellsProgression"]);
    let prepared_spells_change = cls["preparedSpellsChange"].as_str();
    let cantrip_progression = int_array(&cls["cantripProgression"]);
    let spells_known_progression_fixed = int_array(&cls["spellsKnownProgressionFixed"]);
    let feat_progression = cls.get("featProgression");
    let tool_proficiencies = cls["startingProficiencies"].get("tools");

    let row = sqlx::query!(
        r#"
        INSERT INTO classes (
            name, source_id, hit_die, proficiency_saves,
            spellcasting_ability, caster_progression,
            skill_choices, starting_equipment, multiclass_requirements,
            class_table, subclass_title, edition, asi_levels,
            weapon_proficiencies, armor_proficiencies,
            spell_slots, additional_spells,
            primary_ability, prepared_spells_progression, prepared_spells_change,
            cantrip_progression, spells_known_progression_fixed, feat_progression,
            primary_ability_groups, tool_proficiencies
        )
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25)
        ON CONFLICT (name, source_id) DO UPDATE
            SET hit_die = CASE WHEN EXCLUDED.hit_die = -1 THEN classes.hit_die ELSE EXCLUDED.hit_die END,
                asi_levels = CASE WHEN EXCLUDED.asi_levels IS NULL THEN classes.asi_levels ELSE EXCLUDED.asi_levels END,
                spellcasting_ability = COALESCE(EXCLUDED.spellcasting_ability, classes.spellcasting_ability),
                caster_progression = COALESCE(EXCLUDED.caster_progression, classes.caster_progression),
                weapon_proficiencies = CASE WHEN cardinality(EXCLUDED.weapon_proficiencies) = 0 THEN classes.weapon_proficiencies ELSE EXCLUDED.weapon_proficiencies END,
                armor_proficiencies = CASE WHEN cardinality(EXCLUDED.armor_proficiencies) = 0 THEN classes.armor_proficiencies ELSE EXCLUDED.armor_proficiencies END,
                skill_choices = CASE WHEN EXCLUDED.skill_choices IS NULL OR EXCLUDED.skill_choices = 'null'::jsonb THEN classes.skill_choices ELSE EXCLUDED.skill_choices END,
                starting_equipment = CASE WHEN EXCLUDED.starting_equipment IS NULL OR EXCLUDED.starting_equipment = 'null'::jsonb THEN classes.starting_equipment ELSE EXCLUDED.starting_equipment END,
                multiclass_requirements = CASE WHEN EXCLUDED.multiclass_requirements IS NULL OR EXCLUDED.multiclass_requirements = 'null'::jsonb THEN classes.multiclass_requirements ELSE EXCLUDED.multiclass_requirements END,
                class_table = CASE WHEN EXCLUDED.class_table IS NULL OR EXCLUDED.class_table = 'null'::jsonb THEN classes.class_table ELSE EXCLUDED.class_table END,
                edition = COALESCE(EXCLUDED.edition, classes.edition),
                spell_slots = CASE WHEN EXCLUDED.spell_slots IS NULL OR EXCLUDED.spell_slots = 'null'::jsonb THEN classes.spell_slots ELSE EXCLUDED.spell_slots END,
                additional_spells = CASE WHEN EXCLUDED.additional_spells IS NULL OR EXCLUDED.additional_spells = 'null'::jsonb THEN classes.additional_spells ELSE EXCLUDED.additional_spells END,
                primary_ability = CASE WHEN EXCLUDED.primary_ability IS NULL OR cardinality(EXCLUDED.primary_ability) = 0 THEN classes.primary_ability ELSE EXCLUDED.primary_ability END,
                prepared_spells_progression = CASE WHEN EXCLUDED.prepared_spells_progression IS NULL THEN classes.prepared_spells_progression ELSE EXCLUDED.prepared_spells_progression END,
                prepared_spells_change = COALESCE(EXCLUDED.prepared_spells_change, classes.prepared_spells_change),
                cantrip_progression = CASE WHEN EXCLUDED.cantrip_progression IS NULL THEN classes.cantrip_progression ELSE EXCLUDED.cantrip_progression END,
                spells_known_progression_fixed = CASE WHEN EXCLUDED.spells_known_progression_fixed IS NULL THEN classes.spells_known_progression_fixed ELSE EXCLUDED.spells_known_progression_fixed END,
                feat_progression = CASE WHEN EXCLUDED.feat_progression IS NULL OR EXCLUDED.feat_progression = 'null'::jsonb THEN classes.feat_progression ELSE EXCLUDED.feat_progression END,
                primary_ability_groups = CASE WHEN EXCLUDED.primary_ability_groups IS NULL OR EXCLUDED.primary_ability_groups = 'null'::jsonb THEN classes.primary_ability_groups ELSE EXCLUDED.primary_ability_groups END,
                tool_proficiencies = CASE WHEN EXCLUDED.tool_proficiencies IS NULL OR EXCLUDED.tool_proficiencies = 'null'::jsonb THEN classes.tool_proficiencies ELSE EXCLUDED.tool_proficiencies END
        RETURNING id
        "#,
        name,
        source_id,
        hit_die,
        &cls["proficiency"]
            .as_array()
            .map(|a| a
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect::<Vec<_>>())
            .unwrap_or_default(),
        spellcasting_ability,
        caster_progression,
        cls["startingProficiencies"]["skills"],
        cls["startingEquipment"],
        cls.get("multiclassing"),
        cls["classTableGroups"],
        cls["subclassTitle"].as_str().unwrap_or("Subclass"),
        edition,
        &asi_levels,
        &cls["startingProficiencies"]["weapons"]
            .as_array()
            .map(|a| a
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect::<Vec<_>>())
            .unwrap_or_default(),
        &cls["startingProficiencies"]["armor"]
            .as_array()
            .map(|a| a
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect::<Vec<_>>())
            .unwrap_or_default(),
        &spell_slots,
        additional_spells,
        &primary_ability,
        &prepared_spells_progression,
        prepared_spells_change,
        &cantrip_progression,
        &spells_known_progression_fixed,
        feat_progression,
        primary_ability_groups,
        tool_proficiencies,
    )
    .fetch_one(pool)
    .await?;
    Ok(row.id)
}

#[cfg(test)]
mod tests {
    use super::extract_asi_levels;
    use serde_json::json;

    #[test]
    fn extract_asi_levels_filters_by_class_source() {
        let features = json!([
            "Ability Score Improvement|Wizard|XPHB|4",
            "Ability Score Improvement|Wizard|XPHB|8",
            "Ability Score Improvement|Wizard|XPHB|12",
            "Ability Score Improvement|Wizard|XPHB|16",
            "Ability Score Improvement|Wizard|PHB|19",
            "Epic Boon|Wizard|XPHB|19"
        ]);

        assert_eq!(extract_asi_levels(&features, "XPHB"), vec![4, 8, 12, 16]);
        assert_eq!(extract_asi_levels(&features, "PHB"), vec![19]);
    }
}
