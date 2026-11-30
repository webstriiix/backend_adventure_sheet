use super::import_helpers::{get_source_id, upsert_source};
use serde_json::Value;
use sqlx::PgPool;
use std::collections::HashMap;
use tracing;

/// Extract feat name from entries (walks nested structure)
pub fn extract_feat_name_from_entries(entries: &Value) -> Option<String> {
    fn walk(val: &Value) -> Option<String> {
        match val {
            Value::String(s) => {
                if let Some(start) = s.find("{@feat ") {
                    let after_prefix = &s[start + 7..];
                    if let Some(end) = after_prefix.find('}') {
                        let inner = &after_prefix[..end];
                        let name = inner.split('|').next().unwrap_or(inner);
                        return Some(name.to_string());
                    }
                }
                None
            }
            Value::Array(arr) => {
                for item in arr {
                    if let Some(r) = walk(item) {
                        return Some(r);
                    }
                }
                None
            }
            Value::Object(map) => {
                for v in map.values() {
                    if let Some(r) = walk(v) {
                        return Some(r);
                    }
                }
                None
            }
            _ => None,
        }
    }
    walk(entries)
}

/// Flatten nested entries structure into a Vec of strings
fn flatten_entries(val: &Value, result: &mut Vec<String>) {
    match val {
        Value::String(s) => {
            result.push(s.clone());
        }
        Value::Array(arr) => {
            for item in arr {
                flatten_entries(item, result);
            }
        }
        Value::Object(map) => {
            // Check if this is an entries object
            if let Some(type_val) = map.get("type") {
                if type_val.as_str() == Some("entries") {
                    if let Some(entries_val) = map.get("entries") {
                        flatten_entries(entries_val, result);
                    }
                } else {
                    // Recurse into all values
                    for v in map.values() {
                        flatten_entries(v, result);
                    }
                }
            } else {
                // Recurse into all values
                for v in map.values() {
                    flatten_entries(v, result);
                }
            }
        }
        _ => {} // Ignore other types (numbers, booleans, null)
    }
}

/// Extract flattened string entries from fluff data
fn extract_fluff_entries(fluff: &Value) -> Vec<String> {
    let mut result = Vec::new();
    if let Some(entries) = fluff.get("entries") {
        flatten_entries(entries, &mut result);
    }
    result
}

/// Extract image path from fluff data
fn extract_image_path(fluff: &Value) -> Option<String> {
    fluff
        .get("images")
        .and_then(|imgs| imgs.as_array())
        .and_then(|arr| arr.first())
        .and_then(|img| img.get("href"))
        .and_then(|href| href.get("path"))
        .and_then(|path| path.as_str())
        .map(|s| s.to_string())
}

pub async fn import_backgrounds(pool: &PgPool, data: &Value) -> anyhow::Result<()> {
    tracing::info!("Starting import of backgrounds from JSON data");

    // Load fluff data from separate file
    let fluff_data = std::fs::read_to_string("adventure_sheet_json/data/fluff-backgrounds.json")?;
    let fluff_json: Value = serde_json::from_str(&fluff_data)?;

    // Build lookup map: (name, source) -> (fluff_entries, image_url)
    let mut fluff_map: HashMap<(String, String), (Vec<String>, Option<String>)> = HashMap::new();

    if let Some(background_fluff) = fluff_json.get("backgroundFluff").and_then(|v| v.as_array()) {
        for bg_fluff in background_fluff {
            if let (Some(name), Some(source)) = (
                bg_fluff.get("name").and_then(|v| v.as_str()),
                bg_fluff.get("source").and_then(|v| v.as_str()),
            ) {
                let fluff_entries = extract_fluff_entries(bg_fluff);
                let image_url = extract_image_path(bg_fluff);

                fluff_map.insert(
                    (name.to_string(), source.to_string()),
                    (fluff_entries, image_url),
                );
            }
        }
    }

    let bgs = match data["background"].as_array() {
        Some(b) => b,
        None => return Ok(()),
    };

    tracing::info!(count = bgs.len(), "Importing backgrounds");

    for bg in bgs {
        let source_slug = bg["source"].as_str().unwrap_or("PHB");
        upsert_source(pool, source_slug, false).await?;
        let source_id = get_source_id(pool, source_slug).await?;

        let ability_bonuses = bg.get("ability").cloned();
        let has_structured_feat = bg.get("feat").is_some();
        let has_entry_feat = extract_feat_name_from_entries(&bg["entries"]).is_some();
        let grants_bonus_feat = has_structured_feat || has_entry_feat;

        let granted_feat_id: Option<i32> = if let Some(feat_val) = bg.get("feat") {
            let feat_name = feat_val
                .as_array()
                .and_then(|a| a.first())
                .or_else(|| {
                    if feat_val.is_object() {
                        Some(feat_val)
                    } else {
                        None
                    }
                })
                .and_then(|o| o.get("name"))
                .and_then(|n| n.as_str());

            match feat_name {
                Some(name) => {
                    sqlx::query_scalar!("SELECT id FROM feats WHERE name = $1 LIMIT 1", name)
                        .fetch_optional(pool)
                        .await?
                }
                None => None,
            }
        } else if let Some(feat_name) = extract_feat_name_from_entries(&bg["entries"]) {
            sqlx::query_scalar!("SELECT id FROM feats WHERE name = $1 LIMIT 1", feat_name)
                .fetch_optional(pool)
                .await?
        } else {
            None
        };

        // Get fluff data for this background
        let bg_name = bg["name"].as_str().unwrap_or("").to_string();
        let (fluff_entries, image_url) = fluff_map
            .get(&(bg_name.clone(), source_slug.to_string()))
            .cloned()
            .unwrap_or((Vec::new(), None));

        // Prepare final entries: prepend fluff text to existing entries
        let mut final_entries = bg["entries"].clone();
        if !fluff_entries.is_empty() {
            // Convert fluff entries to JSON values
            let fluff_json_values: Vec<Value> = fluff_entries
                .iter()
                .map(|s| Value::String(s.clone()))
                .collect();

            // Create new array: fluff entries + existing entries
            let mut combined = fluff_json_values.clone();
            if let Some(existing_arr) = final_entries.as_array_mut() {
                combined.append(existing_arr);
                final_entries = Value::Array(combined);
            } else {
                // If existing entries is not an array, wrap it and prepend fluff
                let mut combined = fluff_json_values.clone();
                if final_entries != Value::Null {
                    combined.push(final_entries.clone());
                }
                final_entries = Value::Array(combined);
            }
        }

        sqlx::query!(
            r#"
            INSERT INTO backgrounds (
                name, source_id, skill_proficiencies, tool_proficiencies,
                language_count, starting_equipment, ability_bonuses,
                grants_bonus_feat, granted_feat_id, entries, image_url, fluff_text,
                language_proficiencies
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
            ON CONFLICT (name, source_id) DO UPDATE SET
                skill_proficiencies = EXCLUDED.skill_proficiencies,
                tool_proficiencies = EXCLUDED.tool_proficiencies,
                language_count = EXCLUDED.language_count,
                starting_equipment = EXCLUDED.starting_equipment,
                ability_bonuses = EXCLUDED.ability_bonuses,
                grants_bonus_feat = EXCLUDED.grants_bonus_feat,
                granted_feat_id = EXCLUDED.granted_feat_id,
                entries = EXCLUDED.entries,
                image_url = EXCLUDED.image_url,
                fluff_text = EXCLUDED.fluff_text,
                language_proficiencies = EXCLUDED.language_proficiencies
            "#,
            bg["name"].as_str().unwrap_or(""),
            source_id,
            bg.get("skillProficiencies"),
            bg.get("toolProficiencies"),
            bg.get("languageProficiencies")
                .and_then(|l| l.as_array())
                .map(|a| a.len() as i32)
                .or(Some(0)),
            bg.get("startingEquipment"),
            ability_bonuses,
            grants_bonus_feat,
            granted_feat_id,
            final_entries,
            image_url,
            // fluff_text: join fluff entries with newlines, or None if empty
            if fluff_entries.is_empty() {
                None
            } else {
                Some(fluff_entries.join("\n\n"))
            },
            bg.get("languageProficiencies"),
        )
        .execute(pool)
        .await?;
    }

    tracing::info!(
        count = bgs.len(),
        "Successfully imported {} background records.",
        bgs.len()
    );

    Ok(())
}
