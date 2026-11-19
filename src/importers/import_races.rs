// Preserve nested conditionals for parsing complex rich text and dynamic race JSON structures
#![allow(clippy::collapsible_if)]

use super::import_helpers::{get_race_id, get_source_id, upsert_source};
use serde_json::{Value, json};
use sqlx::PgPool;
use tracing;

pub async fn import_races(pool: &PgPool, data: &Value) -> anyhow::Result<()> {
    tracing::info!("Starting import of races from JSON data");
    // Races
    if let Some(races) = data["race"].as_array() {
        tracing::info!(count = races.len(), "Importing races");
        for r in races {
            let source_slug = r["source"].as_str().unwrap_or("PHB");
            upsert_source(pool, source_slug, false).await?;
            let source_id = get_source_id(pool, source_slug).await?;

            let race_name = r["name"].as_str().unwrap_or("");
            let race_source = r["source"].as_str().unwrap_or("");
            let grants_bonus_feat = race_name == "Human (Variant)"
                || race_name == "Custom Lineage"
                || (race_name == "Human" && (race_source == "XPHB" || race_source == "PHB"));

            sqlx::query!(
                r#"
                INSERT INTO races (
                    name, source_id, size, speed, ability_bonuses, entries,
                    age_description, alignment_description,
                    skill_proficiencies, language_proficiencies, trait_tags, grants_bonus_feat
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
                ON CONFLICT (name, source_id) DO UPDATE SET
                    speed = EXCLUDED.speed,
                    entries = EXCLUDED.entries,
                    grants_bonus_feat = EXCLUDED.grants_bonus_feat
                "#,
                race_name,
                source_id,
                &r["size"]
                    .as_array()
                    .map(|a| a
                        .iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect::<Vec<_>>())
                    .unwrap_or_default(),
                r.get("speed").cloned().unwrap_or(json!("30")),
                r.get("ability").cloned().unwrap_or(json!([])),
                r["entries"],
                r["age"]
                    .as_str()
                    .map(|s| s.to_string())
                    .or_else(|| r["age"]["entries"]
                        .as_array()
                        .map(|_| "See entries".to_string())),
                r["alignment"].as_str().map(|s| s.to_string()).or_else(|| {
                    r["alignment"]["entries"]
                        .as_array()
                        .map(|_| "See entries".to_string())
                }),
                r.get("skillProficiencies"),
                r.get("languageProficiencies"),
                &r["traitTags"]
                    .as_array()
                    .map(|a| a
                        .iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect::<Vec<_>>())
                    .unwrap_or_default(),
                grants_bonus_feat,
            )
            .execute(pool)
            .await?;
        }
    }

    // Subraces
    if let Some(subraces) = data["subrace"].as_array() {
        tracing::info!(count = subraces.len(), "Importing subraces");
        for sr in subraces {
            let source_slug = sr["source"].as_str().unwrap_or("PHB");
            upsert_source(pool, source_slug, false).await?;
            let source_id = get_source_id(pool, source_slug).await?;

            let race_name = sr["raceName"]
                .as_str()
                .or_else(|| sr["_copy"]["raceName"].as_str())
                .unwrap_or("");
            let race_source = sr["raceSource"]
                .as_str()
                .or_else(|| sr["_copy"]["raceSource"].as_str())
                .unwrap_or("PHB");

            if let Ok(race_id) = get_race_id(pool, race_name, race_source).await {
                sqlx::query!(
                    r#"
                    INSERT INTO subraces (name, source_id, race_id, speed, ability_bonuses, entries)
                    VALUES ($1, $2, $3, $4, $5, $6)
                    ON CONFLICT (name, source_id, race_id) DO UPDATE SET
                        ability_bonuses = EXCLUDED.ability_bonuses,
                        entries = EXCLUDED.entries
                    "#,
                    sr["name"].as_str().unwrap_or(""),
                    source_id,
                    race_id,
                    sr.get("speed"),
                    sr.get("ability"),
                    sr.get("entries").cloned().unwrap_or(json!([])),
                )
                .execute(pool)
                .await?;

                // --- heuristics: detect options in subrace entries ---
                let entries_text = flatten_entries_text(sr.get("entries").unwrap_or(&json!([])));

                // cantrip option
                if entries_text.to_lowercase().contains("cantrip") {
                    sqlx::query!(
                        r#"INSERT INTO race_options (race_id, subrace_id, source_id, option_type, choices, min_choose, max_choose, note)
                           VALUES ($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING"#,
                        race_id,
                        // subrace id unknown at this point in this import pass; we'll resolve by name+source later
                        None::<i32>,
                        source_id,
                        "cantrip",
                        None::<serde_json::Value>,
                        1_i32,
                        1_i32,
                        Some("Detected cantrip option from entries"),
                    )
                    .execute(pool)
                    .await?;
                }

                // variable trait hints
                if entries_text.to_lowercase().contains("one of the following")
                    || entries_text
                        .to_lowercase()
                        .contains("one of the following options")
                {
                    sqlx::query!(
                        r#"INSERT INTO race_options (race_id, subrace_id, source_id, option_type, choices, min_choose, max_choose, note)
                           VALUES ($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING"#,
                        race_id,
                        None::<i32>,
                        source_id,
                        "variable_trait",
                        None::<serde_json::Value>,
                        1_i32,
                        1_i32,
                        Some("Detected variable trait choices from entries"),
                    )
                    .execute(pool)
                    .await?;
                }
            }
        }
    }

    // --- heuristics: detect options in races (top-level) ---
    if let Some(races) = data["race"].as_array() {
        tracing::info!(
            "Running heuristic detection for race options (bonus feats, cantrips, variable traits)"
        );
        for r in races {
            let source_slug = r["source"].as_str().unwrap_or("PHB");
            let source_id = get_source_id(pool, source_slug).await?;
            let race_name = r["name"].as_str().unwrap_or("");
            if let Ok(race_id) = get_race_id(pool, race_name, source_slug).await {
                // grants bonus feat -> create a race_options row for feat choice
                let race_source = r["source"].as_str().unwrap_or("");
                let grants_bonus_feat = race_name == "Human (Variant)"
                    || race_name == "Custom Lineage"
                    || (race_name == "Human" && (race_source == "XPHB" || race_source == "PHB"));
                if grants_bonus_feat {
                    sqlx::query!(
                        r#"INSERT INTO race_options (race_id, subrace_id, source_id, option_type, choices, min_choose, max_choose, note)
                           VALUES ($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT (race_id, subrace_id, source_id, option_type) DO NOTHING"#,
                        race_id,
                        None::<i32>,
                        source_id,
                        "feat",
                        None::<serde_json::Value>,
                        1_i32,
                        1_i32,
                        Some("Human variant or similar grants a bonus feat"),
                    )
                    .execute(pool)
                    .await?;
                }

                // detect cantrip or variable trait in top-level entries
                let entries_text = flatten_entries_text(r.get("entries").unwrap_or(&json!([])));
                if entries_text.to_lowercase().contains("cantrip") {
                    sqlx::query!(
                        r#"INSERT INTO race_options (race_id, subrace_id, source_id, option_type, choices, min_choose, max_choose, note)
                           VALUES ($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT (race_id, subrace_id, source_id, option_type) DO NOTHING"#,
                        race_id,
                        None::<i32>,
                        source_id,
                        "cantrip",
                        None::<serde_json::Value>,
                        1_i32,
                        1_i32,
                        Some("Detected cantrip option from entries"),
                    )
                    .execute(pool)
                    .await?;
                }
                if entries_text.to_lowercase().contains("one of the following")
                    || entries_text
                        .to_lowercase()
                        .contains("one of the following options")
                {
                    sqlx::query!(
                        r#"INSERT INTO race_options (race_id, subrace_id, source_id, option_type, choices, min_choose, max_choose, note)
                           VALUES ($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING"#,
                        race_id,
                        None::<i32>,
                        source_id,
                        "variable_trait",
                        None::<serde_json::Value>,
                        1_i32,
                        1_i32,
                        Some("Detected variable trait choices from entries"),
                    )
                    .execute(pool)
                    .await?;
                }
            }
        }
    }

    tracing::info!("Successfully imported all races, subraces, and race options");

    // Import XPHB lineages (Elf lineages, Goliath ancestries, etc.)
    import_xphb_lineages(pool, data).await?;

    Ok(())
}

/// Generic parser for XPHB race lineages (table or list nested inside entries)
pub async fn import_xphb_lineages(pool: &PgPool, data: &Value) -> anyhow::Result<()> {
    // Ensure source exists
    super::import_helpers::upsert_source(pool, "XPHB", false).await?;

    if let Some(races) = data["race"].as_array() {
        for r in races {
            let source_slug = r["source"].as_str().unwrap_or("");
            if source_slug != "XPHB" {
                continue;
            }
            let race_name = r["name"].as_str().unwrap_or("");
            let source_id = get_source_id(pool, source_slug).await?;
            let race_id = match get_race_id(pool, race_name, source_slug).await {
                Ok(id) => id,
                Err(_) => {
                    // Upsert basic race stub if not yet imported
                    let id: i32 = sqlx::query_scalar(
                        "INSERT INTO races (name, source_id, size, speed, ability_bonuses, entries)
                         VALUES ($1, $2, ARRAY['M']::text[], '30'::jsonb, '[]'::jsonb, '[]'::jsonb)
                         ON CONFLICT (name, source_id) DO UPDATE SET name = EXCLUDED.name
                         RETURNING id",
                    )
                    .bind(race_name)
                    .bind(source_id)
                    .fetch_one(pool)
                    .await?;
                    id
                }
            };
            parse_racial_lineages(pool, race_id, source_id, r, race_name).await?;
        }
    }
    Ok(())
}

/// Generic lineage parser — handles Elf/Dragonborn/Tiefling (table)
/// and Goliath/Gnome/Aasimar (list) by scanning nested entries one level deep.
async fn parse_racial_lineages(
    pool: &PgPool,
    race_id: i32,
    source_id: i32,
    race_data: &Value,
    race_name: &str,
) -> anyhow::Result<()> {
    let entries = match race_data["entries"].as_array() {
        Some(e) => e,
        None => return Ok(()),
    };

    for entry in entries {
        let entry_obj = match entry.as_object() {
            Some(o) => o,
            None => continue,
        };
        if entry_obj.get("type").and_then(|t| t.as_str()) != Some("entries") {
            continue;
        }
        let section_name = entry_obj.get("name").and_then(|n| n.as_str()).unwrap_or("");
        let lineage_type = section_name_to_lineage_type(section_name);

        let sub_entries = match entry_obj.get("entries").and_then(|e| e.as_array()) {
            Some(e) => e,
            None => continue,
        };
        for sub in sub_entries {
            let sub_obj = match sub.as_object() {
                Some(o) => o,
                None => continue,
            };
            match sub_obj.get("type").and_then(|t| t.as_str()) {
                Some("table") => {
                    parse_lineage_table(
                        pool,
                        race_id,
                        source_id,
                        sub_obj,
                        lineage_type.as_str(),
                        race_data.get("additionalSpells"),
                    )
                    .await?;
                }
                Some("list") => {
                    parse_lineage_list(
                        pool,
                        race_id,
                        source_id,
                        sub_obj,
                        lineage_type.as_str(),
                        race_data.get("additionalSpells"),
                    )
                    .await?;
                }
                _ => {}
            }
        }
    }
    let _ = race_name; // race name not used; lineage_type derived from section name
    Ok(())
}

/// Derive lineage_type slug from section name (e.g. "Elven Lineage" -> "elven_lineage")
fn section_name_to_lineage_type(name: &str) -> String {
    name.to_lowercase().replace(' ', "_")
}

/// Parse table-style lineages (Elf, Dragonborn, Tiefling)
#[allow(clippy::too_many_arguments)]
async fn parse_lineage_table(
    pool: &PgPool,
    race_id: i32,
    source_id: i32,
    table_obj: &serde_json::Map<String, Value>,
    lineage_type: &str,
    additional_spells: Option<&Value>,
) -> anyhow::Result<()> {
    let rows: Vec<Value> = table_obj
        .get("rows")
        .and_then(|r| r.as_array())
        .cloned()
        .unwrap_or_default();
    let col_labels: Vec<String> = table_obj
        .get("colLabels")
        .and_then(|c| c.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();

    for row in &rows {
        let row_arr = match row.as_array() {
            Some(r) => r,
            None => continue,
        };
        if row_arr.is_empty() {
            continue;
        }
        let lineage_name = row_arr[0].as_str().unwrap_or("").to_string();
        if lineage_name.is_empty() {
            continue;
        }

        let mut description = None::<String>;
        let mut level_1 = None::<String>;
        let mut level_3 = None::<String>;
        let mut level_5 = None::<String>;
        let mut ability_data = None::<Value>;

        for (idx, label) in col_labels.iter().enumerate() {
            if idx >= row_arr.len() {
                continue;
            }
            let cell_text = row_arr[idx].as_str().unwrap_or("");
            let label_lower = label.to_lowercase();

            if label_lower.contains("lineage")
                || label_lower == "dragon"
                || label_lower.contains("legacy")
                || label_lower == "lineage"
            {
                // First column — lineage name, skip
                continue;
            } else if label_lower.contains("level 1") {
                level_1 = Some(cell_text.to_string());
                description = Some(cell_text.to_string());
            } else if label_lower.contains("level 3") {
                level_3 = Some(cell_text.to_string());
            } else if label_lower.contains("level 5") {
                level_5 = Some(cell_text.to_string());
            } else if label_lower.contains("damage") || label_lower.contains("type") {
                // Dragonborn-style table: ["Dragon", "Damage Type"]
                ability_data = Some(json!({"damage_type": cell_text}));
            }
        }

        // Fallback: if colLabels missing, join all cells as description
        if description.is_none() && col_labels.is_empty() && row_arr.len() > 1 {
            description = Some(
                row_arr
                    .iter()
                    .skip(1)
                    .filter_map(|v| v.as_str())
                    .collect::<Vec<_>>()
                    .join("; "),
            );
        }

        let spell_data = build_spell_data(additional_spells, &lineage_name, level_1.as_deref());

        sqlx::query!(
            r#"
            INSERT INTO race_lineages (
                race_id, source_id, lineage_name, lineage_type,
                description, level_1_benefit, level_3_benefit, level_5_benefit,
                spell_data, ability_data
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            ON CONFLICT (race_id, source_id, lineage_name) DO UPDATE SET
                lineage_type = EXCLUDED.lineage_type,
                description = EXCLUDED.description,
                level_1_benefit = EXCLUDED.level_1_benefit,
                level_3_benefit = EXCLUDED.level_3_benefit,
                level_5_benefit = EXCLUDED.level_5_benefit,
                spell_data = EXCLUDED.spell_data,
                ability_data = EXCLUDED.ability_data
            "#,
            race_id,
            source_id,
            lineage_name,
            lineage_type,
            description.as_deref(),
            level_1.as_deref(),
            level_3.as_deref(),
            level_5.as_deref(),
            spell_data.as_ref(),
            ability_data.as_ref(),
        )
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Parse list-style lineages (Goliath, Gnome, Aasimar)
async fn parse_lineage_list(
    pool: &PgPool,
    race_id: i32,
    source_id: i32,
    list_obj: &serde_json::Map<String, Value>,
    lineage_type: &str,
    additional_spells: Option<&Value>,
) -> anyhow::Result<()> {
    let items: Vec<Value> = list_obj
        .get("items")
        .and_then(|i| i.as_array())
        .cloned()
        .unwrap_or_default();

    for item in &items {
        let item_obj = match item.as_object() {
            Some(o) => o,
            None => continue,
        };
        let lineage_name = item_obj
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string();
        if lineage_name.is_empty() {
            continue;
        }

        let description = item_obj
            .get("entries")
            .and_then(|e| e.as_array())
            .and_then(|arr| arr.first())
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let spell_data = build_spell_data(additional_spells, &lineage_name, None);

        sqlx::query!(
            r#"
            INSERT INTO race_lineages (
                race_id, source_id, lineage_name, lineage_type,
                description, level_1_benefit, spell_data, ability_data
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            ON CONFLICT (race_id, source_id, lineage_name) DO UPDATE SET
                lineage_type = EXCLUDED.lineage_type,
                description = EXCLUDED.description,
                level_1_benefit = EXCLUDED.level_1_benefit,
                spell_data = EXCLUDED.spell_data,
                ability_data = EXCLUDED.ability_data
            "#,
            race_id,
            source_id,
            lineage_name,
            lineage_type,
            description.as_deref(),
            description.as_deref(), // level_1_benefit = description for list-style
            spell_data.as_ref(),
            None::<Value>,
        )
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Build spell_data JSONB from additionalSpells matched by lineage_name.
/// Falls back to table "Level 1" text for High Elf placeholder cantrip.
fn build_spell_data(
    additional_spells: Option<&Value>,
    lineage_name: &str,
    level_1_text: Option<&str>,
) -> Option<Value> {
    let arr = additional_spells?.as_array()?;

    for elem in arr {
        let obj = match elem.as_object() {
            Some(o) => o,
            None => continue,
        };
        let elem_name = obj.get("name").and_then(|n| n.as_str());

        // Named element must match exactly; single unnamed element applies to all
        let matched = match elem_name {
            Some(n) => n == lineage_name,
            None => arr.len() == 1,
        };
        if !matched {
            continue;
        }

        let mut result = serde_json::Map::new();

        // Cantrip from known."1" (string array), with High Elf placeholder fallback
        if let Some(known) = obj.get("known").and_then(|k| k.as_object()) {
            if let Some(known_1) = known.get("1") {
                let cantrip = known_1
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_str())
                    .map(clean_spell_name);
                if let Some(c) = cantrip {
                    result.insert("cantrip".to_string(), json!(c));
                } else {
                    // Placeholder object (High Elf) — extract from table Level 1 text
                    if let Some(text) = level_1_text {
                        if let Some(c) = extract_spell_from_rich_text(text) {
                            result.insert("cantrip".to_string(), json!(c));
                        }
                    }
                }
            }
        }

        // Level 3 / 5 from innate.<level>.daily."1"[0]
        if let Some(innate) = obj.get("innate").and_then(|i| i.as_object()) {
            for (key, val) in innate {
                if key != "3" && key != "5" {
                    continue;
                }
                let spell = val
                    .as_object()
                    .and_then(|o| o.get("daily"))
                    .and_then(|d| d.as_object())
                    .and_then(|d| d.get("1"))
                    .and_then(|n| n.as_array())
                    .and_then(|a| a.first())
                    .and_then(|s| s.as_str())
                    .map(clean_spell_name);
                if let Some(s) = spell {
                    if key == "3" {
                        result.insert("level_3_spell".to_string(), json!(s));
                    } else {
                        result.insert("level_5_spell".to_string(), json!(s));
                    }
                }
            }
        }

        if !result.is_empty() {
            return Some(Value::Object(result));
        }
    }
    None
}

/// Extract spell name from {@spell Name|XPHB} rich text
fn extract_spell_from_rich_text(text: &str) -> Option<String> {
    let start = text.find("{@spell ")?;
    let after = &text[start + "{@spell ".len()..];
    let end = after.find('|').unwrap_or(after.len());
    let name = after[..end].trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// Clean spell name: strip |source and #c suffix, then title-case
fn clean_spell_name(s: &str) -> String {
    let base = s.split('|').next().unwrap_or(s);
    let base = base.split('#').next().unwrap_or(base).trim();
    base.split_whitespace()
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    first.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase()
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// --- helper: flatten entries into a single searchable string ---
fn flatten_entries_text(val: &serde_json::Value) -> String {
    fn collect(v: &serde_json::Value, out: &mut String) {
        match v {
            serde_json::Value::String(s) => {
                out.push_str(s);
                out.push(' ');
            }
            serde_json::Value::Array(a) => {
                for item in a {
                    collect(item, out);
                }
            }
            serde_json::Value::Object(o) => {
                if let Some(name) = o.get("name").and_then(|n| n.as_str()) {
                    out.push_str(name);
                    out.push(' ');
                }
                if let Some(entries) = o.get("entries") {
                    collect(entries, out);
                }
                for (_k, v) in o.iter() {
                    if _k != "entries" {
                        collect(v, out);
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = String::new();
    collect(val, &mut out);
    out
}
