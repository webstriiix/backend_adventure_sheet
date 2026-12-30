use super::{AuthUser, verify_character_ownership};
use crate::error::{ValidatedJson, WithJsonRejection};
use crate::{
    db::AppState,
    error::{ErrorResponse, Result},
    models::character::{
        AsiChoice, ChoiceDetail, DecisionPoint, ProgressionManifest, ProgressionPreviewRequest,
        ProgressionPreviewResponse, WeaponMasteryChoice,
    },
};
use axum::{
    Json,
    extract::{Path, State},
};
use serde_json::Value;
use uuid::Uuid;

// GET /characters/:id/progression
#[utoipa::path(
    get,
    path = "/characters/{id}/progression",
    tag = "characters",
    summary = "Get the level progression roadmap and pending decision points",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "Progression roadmap and decision points", body = ProgressionManifest),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_progression(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<ProgressionManifest>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    // Fetch all character classes (primary first)
    let class_rows = sqlx::query!(
        r#"
        SELECT
            c.id as class_id,
            c.name as class_name,
            s.slug as class_source,
            c.asi_levels,
            c.class_table,
            cc.subclass_id,
            cc.level as class_level,
            sc.short_name as "subclass_short_name?"
        FROM character_classes cc
        JOIN classes c ON c.id = cc.class_id
        JOIN sources s ON s.id = c.source_id
        LEFT JOIN subclasses sc ON sc.id = cc.subclass_id
        WHERE cc.character_id = $1
        ORDER BY cc.is_primary DESC, cc.class_id ASC
        "#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    if class_rows.is_empty() {
        return Ok(Json(ProgressionManifest {
            character_id,
            total_level: 0,
            class_name: String::new(),
            class_source: String::new(),
            decision_points: vec![],
        }));
    }

    let primary_class_name = class_rows[0].class_name.clone();
    let primary_class_source = class_rows[0].class_source.clone();

    // Total character level
    let total_level: i32 = class_rows.iter().map(|r| r.class_level).sum();

    // Existing ASI choices
    let asi_choices = sqlx::query_as!(
        AsiChoice,
        r#"
        SELECT id, character_id, level, bump_str, bump_dex, bump_con,
               bump_int, bump_wis, bump_cha, feat_id, class_id, created_at
        FROM character_asi_choices
        WHERE character_id = $1
        ORDER BY level
        "#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    // Existing feats (ASI-sourced)
    let feats = sqlx::query_as!(
        super::feats::CharacterFeatRow,
        r#"
        SELECT id, character_id, feat_id, chosen_ability, uses_remaining, uses_max,
               recharge_on, source_type, gained_at_level, grant_key, spell_list
        FROM character_feats
        WHERE character_id = $1 AND (source_type = 'asi' OR source_type IS NULL)
        ORDER BY gained_at_level
        "#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    // Existing weapon masteries
    let weapon_masteries = sqlx::query_as!(
        WeaponMasteryChoice,
        r#"SELECT id, character_id, mastery_name, source_level, created_at
           FROM character_weapon_masteries WHERE character_id = $1"#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    // Collect filled choices keyed by grant_key across proficiencies, feats, weapon_masteries
    let mut filled_by_grant_key: std::collections::HashMap<String, Vec<ChoiceDetail>> =
        std::collections::HashMap::new();

    let prof_rows = sqlx::query!(
        r#"SELECT id, category, name, proficiency_type, grant_key, expertise_grant_key
           FROM character_proficiencies
           WHERE character_id = $1 AND (grant_key IS NOT NULL OR expertise_grant_key IS NOT NULL)"#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;
    for pr in prof_rows {
        // A skill can fill a proficiency slot and, after an expertise upgrade, an expertise slot.
        for gk in [pr.grant_key, pr.expertise_grant_key].into_iter().flatten() {
            filled_by_grant_key
                .entry(gk)
                .or_default()
                .push(ChoiceDetail {
                    id: format!("proficiency:{}", pr.id),
                    description: format!("{}: {} ({})", pr.category, pr.name, pr.proficiency_type),
                });
        }
    }

    let feat_gk_rows = sqlx::query!(
        r#"SELECT id, feat_id, grant_key
           FROM character_feats
           WHERE character_id = $1 AND grant_key IS NOT NULL"#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;
    for fr in feat_gk_rows {
        if let Some(gk) = fr.grant_key {
            filled_by_grant_key
                .entry(gk)
                .or_default()
                .push(ChoiceDetail {
                    id: format!("character_feat:{}", fr.id),
                    description: format!("Feat #{}", fr.feat_id),
                });
        }
    }

    let wm_gk_rows = sqlx::query!(
        r#"SELECT id, mastery_name, grant_key
           FROM character_weapon_masteries
           WHERE character_id = $1 AND grant_key IS NOT NULL"#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;
    for wr in wm_gk_rows {
        if let Some(gk) = wr.grant_key {
            filled_by_grant_key
                .entry(gk)
                .or_default()
                .push(ChoiceDetail {
                    id: format!("weapon_mastery:{}", wr.id),
                    description: wr.mastery_name,
                });
        }
    }

    // Group asi_choices by level
    let mut asi_by_level: std::collections::HashMap<i32, Vec<&AsiChoice>> =
        std::collections::HashMap::new();
    for ac in &asi_choices {
        asi_by_level.entry(ac.level).or_default().push(ac);
    }

    // Group feats by gained_at_level
    let mut feats_by_level: std::collections::HashMap<i32, Vec<&super::feats::CharacterFeatRow>> =
        std::collections::HashMap::new();
    for f in &feats {
        if let Some(lvl) = f.gained_at_level {
            feats_by_level.entry(lvl).or_default().push(f);
        }
    }

    let mut decision_points: Vec<DecisionPoint> = Vec::new();
    let mut seen_legacy: std::collections::HashSet<(String, i32, String)> =
        std::collections::HashSet::new();

    for cls in &class_rows {
        let weapon_mastery_levels = parse_weapon_mastery_levels(&cls.class_table);

        let subclass_unlock_level = sqlx::query_scalar!(
            "SELECT MIN(level) FROM class_features WHERE class_id = $1 AND is_subclass_gate = true",
            cls.class_id
        )
        .fetch_one(&state.db)
        .await?
        .unwrap_or(3);

        let asi_set: std::collections::HashSet<i32> = cls
            .asi_levels
            .as_ref()
            .map(|v| v.iter().copied().collect())
            .unwrap_or_default();

        for level in 1..=20 {
            let is_locked = level > cls.class_level;

            // ── ASI / Feat decision point ──
            if asi_set.contains(&level) {
                // Only choices taken under this class (or legacy rows with no class).
                let choices_for_level = asi_by_level
                    .get(&level)
                    .into_iter()
                    .flatten()
                    .filter(|ac| ac.class_id.is_none() || ac.class_id == Some(cls.class_id));
                let feats_for_level = feats_by_level.get(&level).into_iter().flatten();

                let mut current_choices: Vec<ChoiceDetail> = Vec::new();

                for ac in choices_for_level {
                    let mut parts = Vec::new();
                    if ac.bump_str > 0 {
                        parts.push(format!("Str +{}", ac.bump_str));
                    }
                    if ac.bump_dex > 0 {
                        parts.push(format!("Dex +{}", ac.bump_dex));
                    }
                    if ac.bump_con > 0 {
                        parts.push(format!("Con +{}", ac.bump_con));
                    }
                    if ac.bump_int > 0 {
                        parts.push(format!("Int +{}", ac.bump_int));
                    }
                    if ac.bump_wis > 0 {
                        parts.push(format!("Wis +{}", ac.bump_wis));
                    }
                    if ac.bump_cha > 0 {
                        parts.push(format!("Cha +{}", ac.bump_cha));
                    }

                    if let Some(feat_id) = ac.feat_id {
                        current_choices.push(ChoiceDetail {
                            id: format!("feat:{}", feat_id),
                            description: format!("Feat #{}", feat_id),
                        });
                    } else if !parts.is_empty() {
                        current_choices.push(ChoiceDetail {
                            id: format!("asi:{}", ac.id),
                            description: parts.join(", "),
                        });
                    }
                }

                for f in feats_for_level {
                    current_choices.push(ChoiceDetail {
                        id: format!("character_feat:{}", f.id),
                        description: format!("Feat #{}", f.feat_id),
                    });
                }

                let status = if is_locked {
                    "locked".into()
                } else if !current_choices.is_empty() {
                    "complete".into()
                } else {
                    "pending".into()
                };

                seen_legacy.insert((cls.class_name.clone(), level, "asi".to_string()));
                decision_points.push(DecisionPoint {
                    level,
                    name: "Ability Score Improvement".into(),
                    r#type: "decision_slot".into(),
                    choice_type: "asi".into(),
                    required_count: 1,
                    status,
                    current_choices,
                    grant_key: None,
                    class_name: Some(cls.class_name.clone()),
                    source_slug: Some(cls.class_source.clone()),
                    subclass_short_name: None,
                    options: None,
                });
            }

            // ── Subclass Selection decision point ──
            if level == subclass_unlock_level {
                let mut sc_choices = Vec::new();
                if let Some(sc_id) = cls.subclass_id {
                    let sc_name =
                        sqlx::query_scalar!("SELECT name FROM subclasses WHERE id = $1", sc_id)
                            .fetch_one(&state.db)
                            .await?;
                    sc_choices.push(ChoiceDetail {
                        id: format!("subclass:{}", sc_id),
                        description: sc_name,
                    });
                }

                let status = if is_locked {
                    "locked".into()
                } else if cls.subclass_id.is_some() {
                    "complete".into()
                } else {
                    "pending".into()
                };

                seen_legacy.insert((cls.class_name.clone(), level, "subclass".to_string()));
                decision_points.push(DecisionPoint {
                    level,
                    name: "Subclass Selection".into(),
                    r#type: "decision_slot".into(),
                    choice_type: "subclass".into(),
                    required_count: 1,
                    status,
                    current_choices: sc_choices,
                    grant_key: None,
                    class_name: Some(cls.class_name.clone()),
                    source_slug: Some(cls.class_source.clone()),
                    subclass_short_name: None,
                    options: None,
                });
            }

            // ── Weapon Mastery decision point ──
            if weapon_mastery_levels.contains_key(&level) {
                let required = weapon_mastery_levels[&level];
                let chosen: Vec<&WeaponMasteryChoice> = weapon_masteries
                    .iter()
                    .filter(|wm| wm.source_level == level)
                    .collect();

                let status = if is_locked {
                    "locked".into()
                } else if chosen.len() as i32 >= required {
                    "complete".into()
                } else if chosen.is_empty() {
                    "pending".into()
                } else {
                    "partial".into()
                };

                seen_legacy.insert((cls.class_name.clone(), level, "weapon_mastery".to_string()));
                decision_points.push(DecisionPoint {
                    level,
                    name: "Weapon Mastery".into(),
                    r#type: "decision_slot".into(),
                    choice_type: "weapon_mastery".into(),
                    required_count: required,
                    status,
                    current_choices: chosen
                        .iter()
                        .map(|wm| ChoiceDetail {
                            id: format!("weapon_mastery:{}", wm.id),
                            description: wm.mastery_name.clone(),
                        })
                        .collect(),
                    grant_key: None,
                    class_name: Some(cls.class_name.clone()),
                    source_slug: Some(cls.class_source.clone()),
                    subclass_short_name: None,
                    options: None,
                });
            }
        }

        let grant_points = query_feature_grant_points(
            &state.db,
            &cls.class_name,
            &cls.class_source,
            cls.subclass_short_name.as_deref(),
            cls.class_level,
            &filled_by_grant_key,
        )
        .await?;

        for gp in grant_points {
            if !seen_legacy.contains(&(cls.class_name.clone(), gp.level, gp.choice_type.clone())) {
                decision_points.push(gp);
            }
        }
    }

    Ok(Json(ProgressionManifest {
        character_id,
        total_level,
        class_name: primary_class_name,
        class_source: primary_class_source,
        decision_points,
    }))
}

async fn query_feature_grant_points(
    pool: &sqlx::PgPool,
    class_name: &str,
    source_slug: &str,
    subclass_short_name: Option<&str>,
    class_level: i32,
    filled_by_grant_key: &std::collections::HashMap<String, Vec<ChoiceDetail>>,
) -> Result<Vec<DecisionPoint>> {
    let sc_short = subclass_short_name.unwrap_or("");
    let rows = sqlx::query!(
        r#"
        SELECT
            grant_key,
            kind,
            source_slug,
            class_name,
            subclass_short_name,
            feature_name,
            level,
            grant_type,
            count,
            options
        FROM feature_grants
        WHERE source_slug = $1
          AND class_name = $2
          AND (
                kind = 'class'
                OR (kind = 'subclass' AND $3 <> '' AND subclass_short_name = $3)
              )
        ORDER BY level ASC, id ASC
        "#,
        source_slug,
        class_name,
        sc_short
    )
    .fetch_all(pool)
    .await?;

    let mut points = Vec::with_capacity(rows.len());
    for r in rows {
        let current_choices = filled_by_grant_key
            .get(&r.grant_key)
            .cloned()
            .unwrap_or_default();
        let status = if r.level > class_level {
            "locked".to_string()
        } else if current_choices.len() as i32 >= r.count {
            "complete".to_string()
        } else if current_choices.is_empty() {
            "pending".to_string()
        } else {
            "partial".to_string()
        };

        points.push(DecisionPoint {
            name: r.feature_name,
            r#type: "feature_grant".to_string(),
            level: r.level,
            choice_type: r.grant_type,
            required_count: r.count,
            current_choices,
            status,
            grant_key: Some(r.grant_key),
            class_name: Some(r.class_name),
            source_slug: Some(r.source_slug),
            subclass_short_name: if r.subclass_short_name.is_empty() {
                None
            } else {
                Some(r.subclass_short_name)
            },
            options: r.options,
        });
    }

    Ok(points)
}

// POST /progression/preview
#[utoipa::path(
    post,
    path = "/progression/preview",
    tag = "characters",
    summary = "Stateless progression preview of decision points for a class/level list",
    security(("bearerAuth" = [])),
    request_body = ProgressionPreviewRequest,
    responses(
        (status = 200, description = "Preview decision points", body = ProgressionPreviewResponse),
        (status = 400, description = "Invalid input", body = ErrorResponse),
        (status = 422, description = "Unprocessable entity", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn preview_progression(
    State(state): State<AppState>,
    ValidatedJson(req): ValidatedJson<ProgressionPreviewRequest>,
) -> Result<Json<ProgressionPreviewResponse>> {
    let total_level: i32 = req.classes.iter().map(|c| c.level).sum();
    let empty_filled = std::collections::HashMap::new();
    let mut decision_points = Vec::new();

    for cls in &req.classes {
        let mut pts = query_feature_grant_points(
            &state.db,
            &cls.class_name,
            &cls.source_slug,
            cls.subclass_short_name.as_deref(),
            cls.level,
            &empty_filled,
        )
        .await?;
        decision_points.append(&mut pts);
    }

    Ok(Json(ProgressionPreviewResponse {
        total_level,
        decision_points,
    }))
}

/// Parse the class_table JSONB to find Weapon Mastery column and detect levels
/// where the required count changes.
/// Returns a map of level -> required_count (number of masteries to choose).
fn parse_weapon_mastery_levels(class_table: &Value) -> std::collections::HashMap<i32, i32> {
    let mut result = std::collections::HashMap::new();

    let arr = match class_table.as_array() {
        Some(a) => a,
        None => return result,
    };

    let first = match arr.first().and_then(|v| v.as_object()) {
        Some(o) => o,
        None => return result,
    };

    let col_labels = match first.get("colLabels").and_then(|v| v.as_array()) {
        Some(l) => l,
        None => return result,
    };

    let mastery_idx = col_labels.iter().position(|label| {
        label
            .as_str()
            .map(|s| s.contains("Weapon Mastery"))
            .unwrap_or(false)
    });

    let mastery_idx = match mastery_idx {
        Some(i) => i,
        None => return result,
    };

    let rows = match first.get("rows").and_then(|v| v.as_array()) {
        Some(r) => r,
        None => return result,
    };

    let mut prev_count: Option<i32> = None;

    for (i, row) in rows.iter().enumerate() {
        let level = (i + 1) as i32;
        let cell = row.get(mastery_idx).and_then(|v| v.as_str());
        let count: i32 = cell.and_then(|s| s.parse().ok()).unwrap_or(0);

        if count > 0 && Some(count) != prev_count {
            result.insert(level, count);
            prev_count = Some(count);
        }
    }

    result
}
