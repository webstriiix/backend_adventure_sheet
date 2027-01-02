// Preserve nested condition checks for readability in complex feat prerequisite evaluations
#![allow(clippy::collapsible_if)]

use super::{AuthUser, verify_character_ownership};
use crate::error::ValidatedJson;
use crate::error::WithJsonRejection;
use crate::{
    db::AppState,
    error::{ErrorResponse, Result},
    models::{
        character::{AsiChoice, AsiChoiceRequest, Character},
        feats::Feat,
    },
};
use axum::{
    Json,
    extract::{Path, State},
};
use tracing;
use uuid::Uuid;

// GET /characters/:id/asi-history
#[utoipa::path(
    get,
    path = "/characters/{id}/asi-history",
    tag = "characters",
    summary = "List ASI and feat choices made by a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "List chosen ASIs and Feats history", body = Vec<AsiChoice>),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_asi_history(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Vec<AsiChoice>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let choices = sqlx::query_as!(
        AsiChoice,
        r#"
        SELECT ac.id, ac.character_id, ac.level, ac.bump_str, ac.bump_dex, ac.bump_con,
               ac.bump_int, ac.bump_wis, ac.bump_cha, ac.feat_id, ac.class_id, ac.created_at
        FROM character_asi_choices ac
        WHERE ac.character_id = $1
        ORDER BY ac.level, ac.id
        "#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(choices))
}

// GET /characters/:id/available-feats
#[utoipa::path(
    get,
    path = "/characters/{id}/available-feats",
    tag = "characters",
    summary = "List feats whose prerequisites a character meets",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "List feats whose prerequisites the character meets", body = Vec<Feat>),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_available_feats(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path(character_id): Path<uuid::Uuid>,
) -> Result<Json<Vec<Feat>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let character = sqlx::query_as!(
        Character,
        r#"
        SELECT c.id, c.user_id, c.name, c.experience_pts, c.race_id, c.subrace_id,
               c.background_id,
               CASE WHEN cc.character_id IS NULL THEN NULL ELSE cc.class_id END AS class_id,
               c.str, c.dex, c.con, c.int, c.wis, c.cha,
               c.max_hp, c.current_hp, c.temp_hp, c.inspiration, c.notes,
               c.death_saves_successes, c.death_saves_failures,
               c.cp, c.sp, c.ep, c.gp, c.pp, c.created_at, c.updated_at, c.languages, c.size
        FROM characters c
        LEFT JOIN character_classes cc ON cc.character_id = c.id AND cc.is_primary = true
        WHERE c.id = $1
        "#,
        character_id
    )
    .fetch_one(&state.db)
    .await?;

    let level_record = sqlx::query!(
        "SELECT COALESCE(SUM(level), 0) as total FROM character_classes WHERE character_id = $1",
        character_id
    )
    .fetch_one(&state.db)
    .await?;
    let char_level = level_record.total.unwrap_or(0) as i32;

    let race_record = sqlx::query!(
        "SELECT r.name FROM races r WHERE r.id = $1",
        character.race_id
    )
    .fetch_optional(&state.db)
    .await?;
    let race_name = race_record.map(|r| r.name).unwrap_or_default();

    let spell_check = sqlx::query!(
        "SELECT 1 as has_magic FROM classes c JOIN character_classes cc ON cc.class_id = c.id WHERE cc.character_id = $1 AND c.spellcasting_ability IS NOT NULL LIMIT 1",
        character_id
    )
    .fetch_optional(&state.db)
    .await?;
    let has_spellcasting = spell_check.is_some();

    let all_feats = sqlx::query_as!(
        Feat,
        r#"
        SELECT
            f.id, f.name, f.source_id, src.slug as source_slug, f.page,
            f.prerequisite, f.ability, f.skill_proficiencies, f.resist,
            f.additional_spells, f.has_uses, f.uses_formula, f.recharge_on, f.entries
        FROM feats f
        JOIN sources src ON src.id = f.source_id
        "#
    )
    .fetch_all(&state.db)
    .await?;

    let mut available = Vec::new();

    for feat in all_feats {
        let mut meets_prereq = true;

        if let Some(prereqs) = &feat.prerequisite {
            if let Some(options) = prereqs.as_array() {
                if !options.is_empty() {
                    let mut option_met = false;
                    for opt in options {
                        let mut this_opt_met = true;
                        if let Some(abilities) = opt.get("ability").and_then(|a| a.as_array()) {
                            for ab in abilities {
                                if let Some(req) = ab.get("str").and_then(|v| v.as_i64()) {
                                    if character.str < req as i32 {
                                        this_opt_met = false;
                                    }
                                }
                                if let Some(req) = ab.get("dex").and_then(|v| v.as_i64()) {
                                    if character.dex < req as i32 {
                                        this_opt_met = false;
                                    }
                                }
                                if let Some(req) = ab.get("con").and_then(|v| v.as_i64()) {
                                    if character.con < req as i32 {
                                        this_opt_met = false;
                                    }
                                }
                                if let Some(req) = ab.get("int").and_then(|v| v.as_i64()) {
                                    if character.int < req as i32 {
                                        this_opt_met = false;
                                    }
                                }
                                if let Some(req) = ab.get("wis").and_then(|v| v.as_i64()) {
                                    if character.wis < req as i32 {
                                        this_opt_met = false;
                                    }
                                }
                                if let Some(req) = ab.get("cha").and_then(|v| v.as_i64()) {
                                    if character.cha < req as i32 {
                                        this_opt_met = false;
                                    }
                                }
                            }
                        }
                        if let Some(level_req) = opt.get("level").and_then(|l| l.as_i64()) {
                            if char_level < level_req as i32 {
                                this_opt_met = false;
                            }
                        }
                        if let Some(race_reqs) = opt.get("race").and_then(|r| r.as_array()) {
                            let mut race_matched = false;
                            for r in race_reqs {
                                if let Some(req_name) = r.get("name").and_then(|n| n.as_str()) {
                                    if race_name.contains(req_name) {
                                        race_matched = true;
                                        break;
                                    }
                                }
                            }
                            if !race_matched {
                                this_opt_met = false;
                            }
                        }
                        if let Some(spell_req) = opt.get("spellcasting").and_then(|s| s.as_bool()) {
                            if spell_req && !has_spellcasting {
                                this_opt_met = false;
                            }
                        }
                        if this_opt_met {
                            option_met = true;
                            break;
                        }
                    }
                    if !option_met {
                        meets_prereq = false;
                    }
                }
            }
        }

        if meets_prereq {
            available.push(feat);
        }
    }

    Ok(Json(available))
}

// POST /characters/:id/asi-choice
#[utoipa::path(
    post,
    path = "/characters/{id}/asi-choice",
    tag = "characters",
    summary = "Apply an ability score improvement or feat choice",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = AsiChoiceRequest,
    responses(
        (status = 200, description = "ASI or Feat choice applied", body = Character),
        (status = 400, description = "Invalid choice or validation error", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 409, description = "Conflict: choice already made for this level", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn choose_asi_or_feat(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path(character_id): Path<uuid::Uuid>,
    ValidatedJson(payload): ValidatedJson<AsiChoiceRequest>,
) -> Result<Json<Character>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let span = tracing::info_span!("wizard_asi_choice", %character_id);
    let _guard = span.enter();

    tracing::info!(character_id = %character_id, "Saving Wizard Step: ASI or Feat Selection");

    let level = payload.gained_at_level.unwrap_or(0);

    // Resolve level from character if not provided
    let resolved_level: i32 = if level == 0 {
        sqlx::query_scalar!(
            "SELECT COALESCE(SUM(level), 1) FROM character_classes WHERE character_id = $1",
            character_id
        )
        .fetch_one(&state.db)
        .await?
        .unwrap_or(1) as i32
    } else {
        level
    };

    // ── Validate against progression rules across all character classes ──
    let class_rows = sqlx::query!(
        r#"
        SELECT cc.class_id, cc.level, cc.is_primary, c.asi_levels
        FROM character_classes cc
        JOIN classes c ON c.id = cc.class_id
        WHERE cc.character_id = $1
        ORDER BY cc.is_primary DESC, cc.class_id ASC
        "#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    let has_asi_at = |asi: &Option<Vec<i32>>| {
        asi.as_ref()
            .is_some_and(|levels| levels.contains(&resolved_level))
    };

    let resolved_class_id: Option<i32> = if let Some(requested) = payload.class_id {
        let row = class_rows
            .iter()
            .find(|r| r.class_id == requested)
            .ok_or_else(|| {
                crate::error::AppError::BadRequest("Character does not have this class".into())
            })?;
        if !has_asi_at(&row.asi_levels) {
            return Err(crate::error::AppError::BadRequest(format!(
                "Level {} is not a valid ASI level for this class",
                resolved_level
            )));
        }
        if resolved_level > row.level {
            return Err(crate::error::AppError::BadRequest(format!(
                "Class level {} has not reached ASI level {}",
                row.level, resolved_level
            )));
        }
        Some(requested)
    } else {
        // Same rule as the migration backfill: a class whose ASI table has this level
        // and whose level reached it (primary preferred).
        class_rows
            .iter()
            .find(|r| has_asi_at(&r.asi_levels) && r.level >= resolved_level)
            .map(|r| r.class_id)
    };

    if resolved_class_id.is_none() {
        let asi_levels: Vec<i32> = class_rows
            .iter()
            .filter_map(|r| r.asi_levels.clone())
            .flatten()
            .collect();

        if !asi_levels.contains(&resolved_level) {
            return Err(crate::error::AppError::BadRequest(format!(
                "Level {} is not a valid ASI level for this class",
                resolved_level
            )));
        }
    }

    let existing = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM character_asi_choices WHERE character_id = $1 AND level = $2 AND COALESCE(class_id, 0) = COALESCE($3, 0)",
        character_id,
        resolved_level,
        resolved_class_id,
    )
    .fetch_one(&state.db)
    .await?
    .unwrap_or(0);

    if existing > 0 {
        return Err(crate::error::AppError::BadRequest(format!(
            "ASI choice already exists for level {}",
            resolved_level
        )));
    }

    if let Some(feat_id) = payload.feat_id {
        let bumps = [
            payload.bump_str.unwrap_or(0),
            payload.bump_dex.unwrap_or(0),
            payload.bump_con.unwrap_or(0),
            payload.bump_int.unwrap_or(0),
            payload.bump_wis.unwrap_or(0),
            payload.bump_cha.unwrap_or(0),
        ];
        if bumps.iter().any(|&b| b < 0) || bumps.iter().sum::<i32>() > 1 {
            return Err(crate::error::AppError::BadRequest(
                "A feat raises ability scores by at most 1".into(),
            ));
        }

        let ability_names = ["str", "dex", "con", "int", "wis", "cha"];
        let chosen_ability = bumps
            .iter()
            .zip(ability_names.iter())
            .find(|(b, _)| **b == 1)
            .map(|(_, name)| *name);

        tracing::info!(%character_id, feat_id, "Character choosing feat");
        let mut tx = state.db.begin().await?;
        super::hp_bonus::before_change(&mut tx, character_id).await?;

        let feat = sqlx::query!(
            "SELECT has_uses, recharge_on FROM feats WHERE id = $1",
            feat_id
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(crate::error::AppError::NotFound("Feat not found".into()))?;

        let max_uses = if feat.has_uses { 1 } else { 0 };
        let source_type = payload.source_type.unwrap_or_else(|| "asi".to_string());

        let total_level = class_rows.iter().map(|r| r.level).sum::<i32>().max(1);
        let max_hp_gain = if bumps.iter().sum::<i32>() > 0 {
            apply_ability_bumps(&mut tx, character_id, total_level, bumps).await?
        } else {
            0
        };

        sqlx::query!(
            r#"
            INSERT INTO character_feats
                (character_id, feat_id, chosen_ability, uses_remaining, uses_max, recharge_on, source_type, gained_at_level)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            "#,
            character_id,
            feat_id,
            chosen_ability,
            max_uses,
            max_uses,
            feat.recharge_on,
            source_type,
            resolved_level,
        )
        .execute(&mut *tx)
        .await?;

        sqlx::query!(
            r#"
            INSERT INTO character_asi_choices
                (character_id, level, bump_str, bump_dex, bump_con, bump_int, bump_wis, bump_cha, feat_id, class_id, max_hp_gain)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            "#,
            character_id,
            resolved_level,
            bumps[0],
            bumps[1],
            bumps[2],
            bumps[3],
            bumps[4],
            bumps[5],
            feat_id,
            resolved_class_id,
            max_hp_gain,
        )
        .execute(&mut *tx)
        .await?;

        super::hp_bonus::after_change(&mut tx, character_id).await?;
        tx.commit().await?;
    } else {
        let bumps = [
            payload.bump_str.unwrap_or(0),
            payload.bump_dex.unwrap_or(0),
            payload.bump_con.unwrap_or(0),
            payload.bump_int.unwrap_or(0),
            payload.bump_wis.unwrap_or(0),
            payload.bump_cha.unwrap_or(0),
        ];

        tracing::info!(
            %character_id,
            str = bumps[0],
            dex = bumps[1],
            con = bumps[2],
            int = bumps[3],
            wis = bumps[4],
            cha = bumps[5],
            "Character choosing ASI"
        );

        let mut tx = state.db.begin().await?;
        let total_level = class_rows.iter().map(|r| r.level).sum::<i32>().max(1);
        let max_hp_gain = apply_ability_bumps(&mut tx, character_id, total_level, bumps).await?;

        sqlx::query!(
            r#"
            INSERT INTO character_asi_choices
                (character_id, level, bump_str, bump_dex, bump_con, bump_int, bump_wis, bump_cha, class_id, max_hp_gain)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            "#,
            character_id,
            resolved_level,
            bumps[0],
            bumps[1],
            bumps[2],
            bumps[3],
            bumps[4],
            bumps[5],
            resolved_class_id,
            max_hp_gain,
        )
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
    }

    tracing::info!(character_id = %character_id, "Updated Stats for character");

    let updated = sqlx::query_as!(
        Character,
        r#"
        SELECT c.id, c.user_id, c.name, c.experience_pts, c.race_id, c.subrace_id,
               c.background_id,
               CASE WHEN cc.character_id IS NULL THEN NULL ELSE cc.class_id END AS class_id,
               c.str, c.dex, c.con, c.int, c.wis, c.cha,
               c.max_hp, c.current_hp, c.temp_hp, c.inspiration, c.notes,
               c.death_saves_successes, c.death_saves_failures,
               c.cp, c.sp, c.ep, c.gp, c.pp, c.created_at, c.updated_at, c.languages, c.size
        FROM characters c
        LEFT JOIN character_classes cc ON cc.character_id = c.id AND cc.is_primary = true
        WHERE c.id = $1
        "#,
        character_id
    )
    .fetch_one(&state.db)
    .await?;

    Ok(Json(updated))
}

async fn apply_ability_bumps(
    conn: &mut sqlx::PgConnection,
    character_id: Uuid,
    total_level: i32,
    bumps: [i32; 6],
) -> Result<i32> {
    let char_row = sqlx::query!(
        "SELECT con, max_hp, current_hp FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_one(&mut *conn)
    .await?;

    let [bump_str, bump_dex, bump_con, bump_int, bump_wis, bump_cha] = bumps;
    let wanted = (crate::rules::ability_modifier(char_row.con + bump_con)
        - crate::rules::ability_modifier(char_row.con))
        * total_level;
    let new_max_hp = (char_row.max_hp + wanted).max(1);
    let max_hp_gain = new_max_hp - char_row.max_hp;
    let new_current_hp = if char_row.current_hp > 0 {
        (char_row.current_hp + max_hp_gain).clamp(1, new_max_hp)
    } else {
        0
    };

    sqlx::query!(
        r#"
        UPDATE characters SET
            str = str + $1, dex = dex + $2, con = con + $3,
            int = int + $4, wis = wis + $5, cha = cha + $6,
            max_hp = $7, current_hp = $8
        WHERE id = $9
        "#,
        bump_str,
        bump_dex,
        bump_con,
        bump_int,
        bump_wis,
        bump_cha,
        new_max_hp,
        new_current_hp,
        character_id
    )
    .execute(&mut *conn)
    .await?;

    Ok(max_hp_gain)
}
