// Lowering a class level or removing a secondary class, and cleaning up everything that
// was gained at the dropped levels (ASIs, feats, masteries, expertise, subclass, HP, hit dice).

use super::{AuthUser, verify_character_ownership};
use crate::error::{ValidatedJson, WithJsonRejection};
use crate::{
    db::AppState,
    error::{AppError, ErrorResponse, Result},
    models::character::Character,
    rules,
};
use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShrinkReport {
    pub level_before: i32,
    pub level_after: i32,
    pub hp_lost: i32,
    pub removed: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct LevelDownRequest {
    /// New class level. Must be >= 1 and lower than the current class level.
    pub level: i32,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ClassShrinkResponse {
    pub character: Character,
    pub class_id: i32,
    pub level_before: i32,
    /// 0 when the class was removed.
    pub level_after: i32,
    pub hp_lost: i32,
    /// Human readable list of what was removed.
    pub removed: Vec<String>,
    pub warnings: Vec<String>,
}

/// Highest spell level (1..=9) a class or subclass slot table allows at `level`,
/// or 0 when it grants no slots. `table` is the `rowsSpellProgression`-style JSON
/// array indexed by class level minus one.
fn max_spell_level_at(table: Option<&serde_json::Value>, level: i32) -> i32 {
    let Some(rows) = table.and_then(|v| v.as_array()) else {
        return 0;
    };
    let parsed: Vec<Vec<i32>> = rows
        .iter()
        .map(|row| {
            row.as_array()
                .map(|cells| {
                    cells
                        .iter()
                        .map(|c| c.as_i64().unwrap_or(0) as i32)
                        .collect()
                })
                .unwrap_or_default()
        })
        .collect();
    rules::single_class_slots(&parsed, level)
        .iter()
        .enumerate()
        .filter(|(_, slots)| **slots > 0)
        .map(|(i, _)| i as i32 + 1)
        .max()
        .unwrap_or(0)
}

/// Shrink (or remove, when `new_level == 0`) one class of a character inside `tx`.
/// The caller commits.
pub async fn shrink_class(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    character_id: Uuid,
    class_id: i32,
    new_level: i32,
) -> Result<ShrinkReport> {
    sqlx::query!(
        "SELECT id FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(AppError::NotFound("Character not found".into()))?;

    super::hp_bonus::before_change(&mut **tx, character_id).await?;

    let cc = sqlx::query!(
        r#"
        SELECT cc.level, cc.subclass_id, cc.is_primary,
               c.name AS class_name, c.hit_die, c.caster_progression,
               c.spell_slots AS "spell_slots?",
               s.slug AS source_slug
        FROM character_classes cc
        JOIN classes c ON c.id = cc.class_id
        JOIN sources s ON s.id = c.source_id
        WHERE cc.character_id = $1 AND cc.class_id = $2
        FOR UPDATE OF cc
        "#,
        character_id,
        class_id
    )
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(AppError::NotFound(
        "Character does not have this class".into(),
    ))?;

    let level_before = cc.level;
    if new_level < 0 || new_level >= level_before {
        return Err(AppError::BadRequest(format!(
            "New level must be lower than the current class level ({})",
            level_before
        )));
    }

    if new_level == 0 {
        if cc.is_primary {
            return Err(AppError::BadRequest(
                "Cannot remove the primary class".into(),
            ));
        }
        let class_count = sqlx::query_scalar!(
            "SELECT COUNT(*) FROM character_classes WHERE character_id = $1",
            character_id
        )
        .fetch_one(&mut **tx)
        .await?
        .unwrap_or(0);
        if class_count <= 1 {
            return Err(AppError::BadRequest(
                "Cannot remove the only class of a character".into(),
            ));
        }
    }

    let mut removed: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    // ── HP: lose the fixed gain of every removed level (level 1 gave no HP when multiclassing)
    let subclass =
        match cc.subclass_id {
            Some(sc_id) => sqlx::query!(
                r#"SELECT name, short_name, unlock_level, spell_slot_table AS "spell_slot_table?"
                   FROM subclasses WHERE id = $1"#,
                sc_id
            )
            .fetch_optional(&mut **tx)
            .await?,
            None => None,
        };

    let capstone_reverted = if level_before == 20 {
        super::capstone::revert(&mut **tx, character_id, class_id).await?
    } else {
        None
    };

    // ── ASIs taken under this class above the new level
    let asi_rows = sqlx::query!(
        r#"
        SELECT ac.id, ac.level, ac.bump_str, ac.bump_dex, ac.bump_con,
               ac.bump_int, ac.bump_wis, ac.bump_cha, ac.feat_id,
               ac.max_hp_gain, f.name AS "feat_name?"
        FROM character_asi_choices ac
        LEFT JOIN feats f ON f.id = ac.feat_id
        WHERE ac.character_id = $1 AND ac.class_id = $2 AND ac.level > $3
        ORDER BY ac.level, ac.id
        "#,
        character_id,
        class_id,
        new_level
    )
    .fetch_all(&mut **tx)
    .await?;

    let char_row = sqlx::query!(
        "SELECT con, max_hp, current_hp FROM characters WHERE id = $1",
        character_id
    )
    .fetch_one(&mut **tx)
    .await?;

    let total_levels: i64 = sqlx::query_scalar!(
        "SELECT COALESCE(SUM(level), 0) FROM character_classes WHERE character_id = $1",
        character_id
    )
    .fetch_one(&mut **tx)
    .await?
    .unwrap_or(0);
    let remaining_levels = (total_levels as i32) - (level_before - new_level);

    let mut con = char_row.con;
    let mut con_hp_lost = 0;
    for asi in asi_rows.iter().rev() {
        let lower = con - asi.bump_con;
        // Skip legacy choices (NULL max_hp_gain) that never increased max HP.
        if asi.max_hp_gain.is_some() {
            con_hp_lost +=
                (rules::ability_modifier(con) - rules::ability_modifier(lower)) * remaining_levels;
        }
        con = lower;
    }

    let con_mod = rules::ability_modifier(char_row.con);
    let per_level =
        rules::calculate_level_up_hp_gain(rules::fixed_hp_per_level(cc.hit_die), con_mod);
    let first_lost_level = std::cmp::max(new_level + 1, 2);
    let lost_levels = if level_before >= first_lost_level {
        level_before - first_lost_level + 1
    } else {
        0
    };
    let new_max_hp = (char_row.max_hp - lost_levels * per_level - con_hp_lost).max(1);
    let mut hp_lost = char_row.max_hp - new_max_hp;
    if let Some(ref rev) = capstone_reverted {
        hp_lost += rev.hp;
        removed.push(format!(
            "-{} {} and -{} {} from the level 20 feature",
            rev.first_amount,
            rev.first_ability.to_uppercase(),
            rev.second_amount,
            rev.second_ability.to_uppercase()
        ));
    }
    let new_current_hp = char_row.current_hp.min(new_max_hp);

    sqlx::query!(
        "UPDATE characters SET max_hp = $1, current_hp = $2, updated_at = NOW() WHERE id = $3",
        new_max_hp,
        new_current_hp,
        character_id
    )
    .execute(&mut **tx)
    .await?;
    if hp_lost > 0 {
        removed.push(format!("{} HP of max HP", hp_lost));
    }

    for asi in &asi_rows {
        let stat_bumps = [
            ("STR", asi.bump_str),
            ("DEX", asi.bump_dex),
            ("CON", asi.bump_con),
            ("INT", asi.bump_int),
            ("WIS", asi.bump_wis),
            ("CHA", asi.bump_cha),
        ];
        let parts: Vec<String> = stat_bumps
            .iter()
            .filter(|(_, v)| *v != 0)
            .map(|(name, v)| format!("+{} {}", v, name))
            .collect();

        if asi.bump_str + asi.bump_dex + asi.bump_con + asi.bump_int + asi.bump_wis + asi.bump_cha
            != 0
        {
            sqlx::query!(
                r#"
                UPDATE characters SET
                    str = str - $1, dex = dex - $2, con = con - $3,
                    int = int - $4, wis = wis - $5, cha = cha - $6
                WHERE id = $7
                "#,
                asi.bump_str,
                asi.bump_dex,
                asi.bump_con,
                asi.bump_int,
                asi.bump_wis,
                asi.bump_cha,
                character_id
            )
            .execute(&mut **tx)
            .await?;
            removed.push(format!(
                "ASI Lv {}: {} removed",
                asi.level,
                parts.join(", ")
            ));
        }

        if let Some(feat_id) = asi.feat_id {
            sqlx::query!(
                r#"
                DELETE FROM character_feats
                WHERE id = (
                    SELECT id FROM character_feats
                    WHERE character_id = $1 AND feat_id = $2 AND gained_at_level = $3
                      AND grant_key IS NULL
                    ORDER BY id LIMIT 1
                )
                "#,
                character_id,
                feat_id,
                asi.level
            )
            .execute(&mut **tx)
            .await?;
            let name = asi
                .feat_name
                .clone()
                .unwrap_or_else(|| format!("#{}", feat_id));
            removed.push(format!("ASI Lv {}: feat {} removed", asi.level, name));
        }
    }

    sqlx::query!(
        "DELETE FROM character_asi_choices WHERE character_id = $1 AND class_id = $2 AND level > $3",
        character_id,
        class_id,
        new_level
    )
    .execute(&mut **tx)
    .await?;

    // ── Feature grants from this class/subclass above the new level
    let subclass_short: Option<String> = subclass.as_ref().map(|s| s.short_name.clone());
    let grant_rows = sqlx::query!(
        r#"
        SELECT grant_key, feature_name, level
        FROM feature_grants
        WHERE level > $1 AND (
            (kind = 'class' AND class_name = $2 AND source_slug = $3)
            OR (kind = 'subclass' AND class_name = $2 AND subclass_short_name = $4)
        )
        "#,
        new_level,
        cc.class_name,
        cc.source_slug,
        subclass_short
    )
    .fetch_all(&mut **tx)
    .await?;

    let feature_by_key: std::collections::HashMap<String, String> = grant_rows
        .iter()
        .map(|g| (g.grant_key.clone(), g.feature_name.clone()))
        .collect();
    let mut keys: Vec<String> = feature_by_key.keys().cloned().collect();

    // Proficiencies from feats taken by this class above the new level
    let feat_prof_keys = sqlx::query_scalar!(
        r#"
        SELECT grant_key AS "key" FROM character_proficiencies
        WHERE character_id = $1 AND grant_key LIKE 'feat:%'
        UNION
        SELECT expertise_grant_key AS "key" FROM character_proficiencies
        WHERE character_id = $1 AND expertise_grant_key LIKE 'feat:%'
        "#,
        character_id
    )
    .fetch_all(&mut **tx)
    .await?;
    for key in feat_prof_keys.into_iter().flatten() {
        let mut parts = key.split(':');
        let _ = parts.next(); // "feat"
        if let (Some(cid_str), Some(lvl_str)) = (parts.next(), parts.next())
            && cid_str.parse::<i32>() == Ok(class_id)
            && lvl_str.parse::<i32>().is_ok_and(|lvl| lvl > new_level)
        {
            keys.push(key);
        }
    }

    if !keys.is_empty() {
        let feat_rows = sqlx::query!(
            r#"
            DELETE FROM character_feats
            WHERE character_id = $1 AND grant_key = ANY($2)
            RETURNING grant_key, feat_id
            "#,
            character_id,
            &keys
        )
        .fetch_all(&mut **tx)
        .await?;
        for row in feat_rows {
            let feature = row
                .grant_key
                .as_ref()
                .and_then(|k| feature_by_key.get(k))
                .cloned()
                .unwrap_or_default();
            removed.push(format!("Feat #{} from {} removed", row.feat_id, feature));
        }

        let mastery_rows = sqlx::query!(
            r#"
            DELETE FROM character_weapon_masteries
            WHERE character_id = $1 AND grant_key = ANY($2)
            RETURNING mastery_name, grant_key
            "#,
            character_id,
            &keys
        )
        .fetch_all(&mut **tx)
        .await?;
        for row in mastery_rows {
            removed.push(format!("Weapon mastery {} removed", row.mastery_name));
        }

        // Expertise granted by a removed feature: downgrade the skill to plain proficiency.
        let downgraded = sqlx::query!(
            r#"
            UPDATE character_proficiencies
            SET proficiency_type = 'proficiency', expertise_grant_key = NULL
            WHERE character_id = $1 AND expertise_grant_key = ANY($2)
            RETURNING name
            "#,
            character_id,
            &keys
        )
        .fetch_all(&mut **tx)
        .await?;
        for row in downgraded {
            removed.push(format!("Expertise in {} removed", row.name));
        }

        // Proficiency slot granted by a removed feature. A row that is still an expertise
        // through another kept choice keeps its row and only loses the grant key.
        let kept_expertise = sqlx::query!(
            r#"
            UPDATE character_proficiencies
            SET grant_key = NULL
            WHERE character_id = $1 AND grant_key = ANY($2)
              AND proficiency_type = 'expertise' AND expertise_grant_key IS NOT NULL
            RETURNING name
            "#,
            character_id,
            &keys
        )
        .fetch_all(&mut **tx)
        .await?;
        for row in kept_expertise {
            warnings.push(format!(
                "{} keeps its expertise from another choice; review its proficiency source manually",
                row.name
            ));
        }

        let prof_rows = sqlx::query!(
            r#"
            DELETE FROM character_proficiencies
            WHERE character_id = $1 AND grant_key = ANY($2)
            RETURNING name, category
            "#,
            character_id,
            &keys
        )
        .fetch_all(&mut **tx)
        .await?;
        for row in prof_rows {
            removed.push(format!(
                "Proficiency {} ({}) removed",
                row.name, row.category
            ));
        }
    }

    // ── Class options picked above the new level: invocations and metamagic have
    // their own table; a fighting style is a feat keyed `option:<class name>:<class id>:<level>:<kind>`.
    let option_names: Vec<String> = sqlx::query_scalar(
        r#"
        DELETE FROM character_optional_features cof
        USING optional_features of
        WHERE of.id = cof.optional_feature_id
          AND cof.character_id = $1 AND cof.class_id = $2 AND cof.gained_at_level > $3
        RETURNING of.name
        "#,
    )
    .bind(character_id)
    .bind(class_id)
    .bind(new_level)
    .fetch_all(&mut **tx)
    .await?;
    for name in option_names {
        removed.push(format!("{name} removed"));
    }
    for name in
        super::optional_features::drop_spells_of_lost_options(&mut **tx, character_id).await?
    {
        removed.push(format!("Spell {name} removed"));
    }

    let style_rows = sqlx::query!(
        r#"
        DELETE FROM character_feats cf
        USING feats f
        WHERE f.id = cf.feat_id AND cf.character_id = $1
          AND cf.grant_key LIKE 'option:%'
          AND split_part(cf.grant_key, ':', 3) = $2::int::text
          AND cf.gained_at_level > $3
        RETURNING f.name
        "#,
        character_id,
        class_id,
        new_level
    )
    .fetch_all(&mut **tx)
    .await?;
    for row in style_rows {
        removed.push(format!("Feat {} removed", row.name));
    }

    // ── Subclass that unlocks above the new level
    let mut final_subclass_id = cc.subclass_id;
    if let Some(sc) = subclass
        .as_ref()
        .filter(|sc| new_level > 0 && new_level < sc.unlock_level)
    {
        final_subclass_id = None;
        removed.push(format!(
            "Subclass {} (unlocks at level {})",
            sc.name, sc.unlock_level
        ));
    }

    // ── Update or delete the class row
    if new_level == 0 {
        sqlx::query!(
            "DELETE FROM character_classes WHERE character_id = $1 AND class_id = $2",
            character_id,
            class_id
        )
        .execute(&mut **tx)
        .await?;
        removed.push(format!("Class {} removed", cc.class_name));
    } else {
        sqlx::query!(
            "UPDATE character_classes SET level = $1, subclass_id = $2 WHERE character_id = $3 AND class_id = $4",
            new_level,
            final_subclass_id,
            character_id,
            class_id
        )
        .execute(&mut **tx)
        .await?;
        removed.push(format!(
            "{} level {} to {}",
            cc.class_name, level_before, new_level
        ));
    }

    // ── Hit dice: drop the die if no class uses it any more, otherwise clamp expended
    let remaining_for_die: i64 = sqlx::query_scalar!(
        r#"
        SELECT SUM(cc.level)::bigint
        FROM character_classes cc
        JOIN classes c ON c.id = cc.class_id
        WHERE cc.character_id = $1 AND c.hit_die = $2
        "#,
        character_id,
        cc.hit_die
    )
    .fetch_one(&mut **tx)
    .await?
    .unwrap_or(0);

    if remaining_for_die == 0 {
        sqlx::query!(
            "DELETE FROM character_hit_dice WHERE character_id = $1 AND die_size = $2",
            character_id,
            cc.hit_die
        )
        .execute(&mut **tx)
        .await?;
    } else {
        sqlx::query!(
            "UPDATE character_hit_dice SET expended = LEAST(expended, $1) WHERE character_id = $2 AND die_size = $3",
            remaining_for_die as i32,
            character_id,
            cc.hit_die
        )
        .execute(&mut **tx)
        .await?;
    }

    // ── Spells granted by this class or its subclass. Removing the class drops all of
    // them; a level-down drops the ones above the highest spell level still allowed.
    // Species, feat and manual spells are kept.
    let (class_max_level, subclass_max_level) = if new_level == 0 {
        (-1, -1)
    } else {
        (
            max_spell_level_at(cc.spell_slots.as_ref(), new_level),
            match final_subclass_id {
                Some(_) => max_spell_level_at(
                    subclass.as_ref().and_then(|s| s.spell_slot_table.as_ref()),
                    new_level,
                ),
                None => -1,
            },
        )
    };
    let dropped_spells = sqlx::query_scalar!(
        r#"
        DELETE FROM character_spells cs
        USING spells s
        WHERE s.id = cs.spell_id AND cs.character_id = $1 AND cs.source_class_id = $2
          AND ((cs.source_type = 'class' AND s.level > $3)
               OR (cs.source_type = 'subclass' AND s.level > $4))
        RETURNING s.name
        "#,
        character_id,
        class_id,
        class_max_level,
        subclass_max_level
    )
    .fetch_all(&mut **tx)
    .await?;
    for name in dropped_spells {
        removed.push(format!("Spell {} removed", name));
    }

    // ── Warnings
    if new_level == 0 {
        let untraced = sqlx::query_scalar!(
            r#"
            SELECT name FROM character_proficiencies
            WHERE character_id = $1 AND source = 'class' AND grant_key IS NULL
              AND category IN ('skill', 'tool')
            ORDER BY name
            "#,
            character_id
        )
        .fetch_all(&mut **tx)
        .await?;
        if !untraced.is_empty() {
            warnings.push(format!(
                "Class proficiencies that cannot be traced to {} (review manually): {}",
                cc.class_name,
                untraced.join(", ")
            ));
        }
    }

    let manual_spells = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM character_spells WHERE character_id = $1 AND source_type = 'manual'",
        character_id
    )
    .fetch_one(&mut **tx)
    .await?
    .unwrap_or(0);
    if manual_spells > 0 {
        warnings.push(format!(
            "{} manual spells aren't tied to a class; review them.",
            manual_spells
        ));
    }

    let bonus_delta = super::hp_bonus::after_change(&mut **tx, character_id).await?;
    if bonus_delta < 0 {
        hp_lost += -bonus_delta;
        removed.push(format!("{} max HP from feats and features", -bonus_delta));
    }

    Ok(ShrinkReport {
        level_before,
        level_after: new_level,
        hp_lost,
        removed,
        warnings,
    })
}

async fn fetch_character(pool: &PgPool, character_id: Uuid) -> Result<Character> {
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
    .fetch_one(pool)
    .await?;
    Ok(character)
}

fn to_response(character: Character, class_id: i32, report: ShrinkReport) -> ClassShrinkResponse {
    ClassShrinkResponse {
        character,
        class_id,
        level_before: report.level_before,
        level_after: report.level_after,
        hp_lost: report.hp_lost,
        removed: report.removed,
        warnings: report.warnings,
    }
}

// POST /characters/:id/classes/:class_id/level-down
#[utoipa::path(
    post,
    path = "/characters/{id}/classes/{class_id}/level-down",
    tag = "characters",
    summary = "Lower a class level and remove what was gained at the dropped levels",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("class_id" = i32, Path, description = "Class ID")
    ),
    request_body = LevelDownRequest,
    responses(
        (status = 200, description = "Class level lowered", body = ClassShrinkResponse),
        (status = 400, description = "Level must be >= 1 and lower than the current class level", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character or class not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn level_down_character_class(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path((character_id, class_id))): WithJsonRejection<Path<(Uuid, i32)>>,
    ValidatedJson(payload): ValidatedJson<LevelDownRequest>,
) -> Result<Json<ClassShrinkResponse>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    if payload.level < 1 {
        return Err(AppError::BadRequest("level must be at least 1".into()));
    }

    let mut tx = state.db.begin().await?;
    let report = shrink_class(&mut tx, character_id, class_id, payload.level).await?;
    tx.commit().await?;

    let character = fetch_character(&state.db, character_id).await?;
    Ok(Json(to_response(character, class_id, report)))
}

// DELETE /characters/:id/classes/:class_id
#[utoipa::path(
    delete,
    path = "/characters/{id}/classes/{class_id}",
    tag = "characters",
    summary = "Remove a secondary class from a character and everything it granted",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("class_id" = i32, Path, description = "Class ID")
    ),
    responses(
        (status = 200, description = "Class removed", body = ClassShrinkResponse),
        (status = 400, description = "Cannot remove the primary class or the only class", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character or class not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn remove_character_class(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path((character_id, class_id))): WithJsonRejection<Path<(Uuid, i32)>>,
) -> Result<Json<ClassShrinkResponse>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let mut tx = state.db.begin().await?;
    let report = shrink_class(&mut tx, character_id, class_id, 0).await?;
    tx.commit().await?;

    let character = fetch_character(&state.db, character_id).await?;
    Ok(Json(to_response(character, class_id, report)))
}
