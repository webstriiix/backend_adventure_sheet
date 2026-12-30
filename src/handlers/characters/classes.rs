use super::{AuthUser, verify_character_ownership};
use crate::error::ValidatedJson;
use crate::error::WithJsonRejection;
use crate::{
    db::AppState,
    error::{AppError, ErrorResponse, Result},
    models::character::{
        AddClassRequest, Character, CharacterClassInfo, CharacterHitDiceResponse, LevelUpClassInfo,
        LevelUpHpGain, LevelUpHpMethod, LevelUpRequest, LevelUpResponse, UpdateClassLevelRequest,
    },
    rules,
};
use axum::{
    Json,
    extract::{Path, State},
};
use rand::SeedableRng;
use uuid::Uuid;

// GET /characters/:id/classes
#[utoipa::path(
    get,
    path = "/characters/{id}/classes",
    tag = "characters",
    summary = "List classes and levels of a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "List character classes and levels", body = Vec<CharacterClassInfo>),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_character_classes(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Vec<CharacterClassInfo>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let rows = sqlx::query_as!(
        CharacterClassInfo,
        r#"
        SELECT
            cc.class_id,
            c.name AS class_name,
            s.slug AS class_source,
            cc.level,
            cc.is_primary,
            cc.subclass_id,
            sc.name AS "subclass_name?",
            sc.short_name AS "subclass_short_name?",
            ss.slug AS "subclass_source?"
        FROM character_classes cc
        JOIN classes c  ON c.id  = cc.class_id
        JOIN sources s  ON s.id  = c.source_id
        LEFT JOIN subclasses sc ON sc.id = cc.subclass_id
        LEFT JOIN sources ss ON ss.id = sc.source_id
        WHERE cc.character_id = $1
        ORDER BY cc.is_primary DESC, c.name
        "#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

// POST /characters/:id/classes
#[utoipa::path(
    post,
    path = "/characters/{id}/classes",
    tag = "characters",
    summary = "Add a class to a character (multiclassing)",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = AddClassRequest,
    responses(
        (status = 200, description = "Class added (multiclassing)", body = Character),
        (status = 400, description = "Multiclass prerequisites not met", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character or class not found", body = ErrorResponse),
        (status = 409, description = "Conflict: class already taken", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn add_character_class(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<AddClassRequest>,
) -> Result<Json<Character>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let span = tracing::info_span!("wizard_add_class", %character_id, class_id = payload.class_id);
    let _guard = span.enter();

    tracing::info!(character_id = %character_id, "Saving Wizard Step: Multiclass Selection");

    let mut tx = state.db.begin().await?;

    super::hp_bonus::before_change(&mut tx, character_id).await?;

    // Lock character row
    sqlx::query!(
        "SELECT id FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound("Character not found".into()))?;

    // Check if character already has this class -> 409 Conflict
    let already_has_class = sqlx::query_scalar!(
        "SELECT 1 FROM character_classes WHERE character_id = $1 AND class_id = $2",
        character_id,
        payload.class_id
    )
    .fetch_optional(&mut *tx)
    .await?;

    if already_has_class.is_some() {
        return Err(AppError::Conflict(
            "Character already has this class".into(),
        ));
    }

    // Check total character level: class level 1 would be added
    let current_total: i64 = sqlx::query_scalar!(
        "SELECT COALESCE(SUM(level), 0) FROM character_classes WHERE character_id = $1",
        character_id
    )
    .fetch_one(&mut *tx)
    .await?
    .unwrap_or(0);

    if current_total + 1 > 20 {
        return Err(AppError::BadRequest(
            "Total character level cannot exceed 20".into(),
        ));
    }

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
    .fetch_one(&mut *tx)
    .await?;

    // Verify Prereqs
    if !payload.ignore_prerequisites {
        let scores = rules::AbilityScores {
            str: character.str,
            dex: character.dex,
            con: character.con,
            int: character.int,
            wis: character.wis,
            cha: character.cha,
        };

        // 1. Check current classes already owned by character
        let current_classes = sqlx::query!(
            r#"
            SELECT c.id, c.name, c.multiclass_requirements, c.primary_ability_groups
            FROM character_classes cc
            JOIN classes c ON c.id = cc.class_id
            WHERE cc.character_id = $1
            ORDER BY cc.is_primary DESC, cc.class_id ASC
            "#,
            character_id
        )
        .fetch_all(&mut *tx)
        .await?;

        for c in current_classes {
            let req = rules::parse_multiclass_requirement(
                &c.name,
                c.multiclass_requirements.as_ref(),
                c.primary_ability_groups.as_ref(),
            );
            if let Err(msg) = rules::check_multiclass_prerequisite(&scores, &req) {
                return Err(AppError::BadRequest(msg));
            }
        }

        // 2. Check target class
        let target_class = sqlx::query!(
            "SELECT name, multiclass_requirements, primary_ability_groups FROM classes WHERE id = $1",
            payload.class_id
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound("Class not found".into()))?;

        let target_req = rules::parse_multiclass_requirement(
            &target_class.name,
            target_class.multiclass_requirements.as_ref(),
            target_class.primary_ability_groups.as_ref(),
        );
        if let Err(msg) = rules::check_multiclass_prerequisite(&scores, &target_req) {
            return Err(AppError::BadRequest(msg));
        }
    }

    sqlx::query!(
        r#"
        INSERT INTO character_classes (character_id, class_id, level, is_primary)
        VALUES ($1, $2, 1, false)
        "#,
        character_id,
        payload.class_id
    )
    .execute(&mut *tx)
    .await?;

    super::hp_bonus::after_change(&mut tx, character_id).await?;
    tx.commit().await?;

    // Grant lineage spells if applicable
    super::race_lineage::grant_lineage_spells_for_character(&state.db, character_id).await?;

    // Refetch in case they needed to see updated logic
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

    Ok(Json(character))
}

// PATCH /characters/:id/classes/:class_id
#[utoipa::path(
    patch,
    path = "/characters/{id}/classes/{class_id}",
    tag = "characters",
    summary = "Update level or subclass of a character class",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("class_id" = i32, Path, description = "Class ID")
    ),
    request_body = UpdateClassLevelRequest,
    responses(
        (status = 200, description = "Character class level or subclass updated", body = Character),
        (status = 400, description = "Total level exceeds 20 or subclass unlock requirements not met", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character or class not found", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_character_class(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, class_id)): Path<(Uuid, i32)>,
    ValidatedJson(payload): ValidatedJson<UpdateClassLevelRequest>,
) -> Result<Json<Character>> {
    if !(1..=20).contains(&payload.level) {
        return Err(AppError::BadRequest(
            "Level must be between 1 and 20".into(),
        ));
    }

    verify_character_ownership(&state.db, character_id, user_id).await?;

    let span = tracing::info_span!("wizard_update_class_level", %character_id, %class_id);
    let _guard = span.enter();

    tracing::info!(character_id = %character_id, class_id, new_level = payload.level, "Saving Wizard Step: Class Level Update");
    let total_level_record = sqlx::query!(
        "SELECT SUM(level) as total_level FROM character_classes WHERE character_id = $1 AND class_id != $2",
        character_id,
        class_id
    )
    .fetch_one(&state.db)
    .await?;

    let other_levels: i64 = total_level_record.total_level.unwrap_or(0);
    if other_levels + (payload.level as i64) > 20 {
        return Err(AppError::BadRequest(
            "Total character level cannot exceed 20".into(),
        ));
    }

    // Verify subclass if provided
    if let Some(sub_id) = payload.subclass_id {
        let subclass = sqlx::query!(
            "SELECT unlock_level FROM subclasses WHERE id = $1 AND class_id = $2",
            sub_id,
            class_id
        )
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::NotFound(
            "Subclass not found for this class".into(),
        ))?;

        if payload.level < subclass.unlock_level {
            return Err(AppError::BadRequest(format!(
                "This subclass unlocks at level {}",
                subclass.unlock_level
            )));
        }
    }

    let mut tx = state.db.begin().await?;
    super::hp_bonus::before_change(&mut tx, character_id).await?;

    let old_level = sqlx::query_scalar!(
        "SELECT level FROM character_classes WHERE character_id = $1 AND class_id = $2 FOR UPDATE",
        character_id,
        class_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound(
        "Character does not have this class".into(),
    ))?;

    if old_level == 20 && payload.level < 20 {
        super::capstone::revert(&mut tx, character_id, class_id).await?;
    }

    sqlx::query!(
        r#"
        UPDATE character_classes
        SET level = $1, subclass_id = COALESCE($2, subclass_id)
        WHERE character_id = $3 AND class_id = $4
        "#,
        payload.level,
        payload.subclass_id,
        character_id,
        class_id
    )
    .execute(&mut *tx)
    .await?;

    if old_level < 20 && payload.level == 20 {
        super::capstone::apply(&mut tx, character_id, class_id, old_level).await?;
    }

    super::hp_bonus::after_change(&mut tx, character_id).await?;
    tx.commit().await?;

    // Grant lineage spells if total level reaches 3 or 5
    super::race_lineage::grant_lineage_spells_for_character(&state.db, character_id).await?;

    // Return the updated character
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

    Ok(Json(character))
}

// POST /characters/:id/classes/:class_id/level-up
#[utoipa::path(
    post,
    path = "/characters/{id}/classes/{class_id}/level-up",
    tag = "characters",
    summary = "Level up a character class by 1 level",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("class_id" = i32, Path, description = "Class ID to level up")
    ),
    request_body = LevelUpRequest,
    responses(
        (status = 200, description = "Class leveled up successfully", body = LevelUpResponse),
        (status = 400, description = "Bad request: level cap exceeded or invalid hp_roll/subclass", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character or class not found, or subclass not found", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn level_up_character_class(
    AuthUser(user_id): AuthUser,
    State(state): State<AppState>,
    WithJsonRejection(Path((character_id, class_id))): WithJsonRejection<Path<(Uuid, i32)>>,
    ValidatedJson(payload): ValidatedJson<LevelUpRequest>,
) -> Result<Json<LevelUpResponse>> {
    let mut rng = rand::rngs::StdRng::from_entropy();
    let resp = level_up_character_class_with_rng(
        &state,
        user_id,
        character_id,
        class_id,
        payload,
        &mut rng,
    )
    .await?;
    Ok(Json(resp))
}

pub async fn level_up_character_class_with_rng<R: rand::RngCore + Send>(
    state: &AppState,
    user_id: Uuid,
    character_id: Uuid,
    class_id: i32,
    payload: LevelUpRequest,
    rng: &mut R,
) -> Result<LevelUpResponse> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let mut tx = state.db.begin().await?;

    super::hp_bonus::before_change(&mut tx, character_id).await?;

    // Lock character row
    let char_row = sqlx::query!(
        "SELECT id, con, max_hp, current_hp FROM characters WHERE id = $1 FOR UPDATE",
        character_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound("Character not found".into()))?;

    // Lock character class row
    let class_row = sqlx::query!(
        "SELECT level, subclass_id FROM character_classes WHERE character_id = $1 AND class_id = $2 FOR UPDATE",
        character_id,
        class_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound("Character does not have this class".into()))?;

    let level_before = class_row.level;
    let level_after = level_before + 1;

    if level_after > 20 {
        return Err(AppError::BadRequest("Class level cannot exceed 20".into()));
    }

    let current_total: i64 = sqlx::query_scalar!(
        "SELECT COALESCE(SUM(level), 0) FROM character_classes WHERE character_id = $1",
        character_id
    )
    .fetch_one(&mut *tx)
    .await?
    .unwrap_or(0);

    if current_total + 1 > 20 {
        return Err(AppError::BadRequest(
            "Total character level cannot exceed 20".into(),
        ));
    }
    let class_info = sqlx::query!("SELECT hit_die FROM classes WHERE id = $1", class_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound("Class not found".into()))?;

    let die_size = class_info.hit_die;
    let con_modifier = rules::ability_modifier(char_row.con);

    let (base, method_str) = match payload.hp_method {
        LevelUpHpMethod::Average => {
            if payload.hp_roll.is_some() {
                return Err(AppError::BadRequest(
                    "hp_roll is not allowed with average hp_method".into(),
                ));
            }
            (rules::fixed_hp_per_level(die_size), "average".to_string())
        }
        LevelUpHpMethod::Roll => {
            let roll = payload.hp_roll.ok_or_else(|| {
                AppError::BadRequest("hp_roll is required with roll hp_method".into())
            })?;
            if !(1..=die_size).contains(&roll) {
                return Err(AppError::BadRequest(format!(
                    "hp_roll must be between 1 and {}",
                    die_size
                )));
            }
            (roll, "roll".to_string())
        }
        LevelUpHpMethod::Auto => {
            if payload.hp_roll.is_some() {
                return Err(AppError::BadRequest(
                    "hp_roll is not allowed with auto hp_method".into(),
                ));
            }
            (rules::roll_die(rng, die_size), "auto".to_string())
        }
    };

    let gained = rules::calculate_level_up_hp_gain(base, con_modifier);
    let new_max_hp = char_row.max_hp + gained;
    let new_current_hp = (char_row.current_hp + gained).min(new_max_hp);

    sqlx::query!(
        "UPDATE characters SET max_hp = $1, current_hp = $2, updated_at = NOW() WHERE id = $3",
        new_max_hp,
        new_current_hp,
        character_id
    )
    .execute(&mut *tx)
    .await?;

    // Subclass handling
    let mut final_subclass_id = class_row.subclass_id;
    if let Some(new_sc_id) = payload.subclass_id {
        let sc = sqlx::query!(
            "SELECT unlock_level FROM subclasses WHERE id = $1 AND class_id = $2",
            new_sc_id,
            class_id
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::NotFound("Subclass not found for this class".into()))?;

        if level_after < sc.unlock_level {
            return Err(AppError::BadRequest(format!(
                "This subclass unlocks at level {}",
                sc.unlock_level
            )));
        }
        final_subclass_id = Some(new_sc_id);
    }

    sqlx::query!(
        "UPDATE character_classes SET level = $1, subclass_id = $2 WHERE character_id = $3 AND class_id = $4",
        level_after,
        final_subclass_id,
        character_id,
        class_id
    )
    .execute(&mut *tx)
    .await?;

    let sc_gate_level: i32 = sqlx::query_scalar!(
        "SELECT MIN(level) FROM class_features WHERE class_id = $1 AND is_subclass_gate = true",
        class_id
    )
    .fetch_one(&mut *tx)
    .await?
    .unwrap_or(3);

    let subclass_pending = final_subclass_id.is_none() && level_after >= sc_gate_level;

    // Ensure character_hit_dice row exists for this die_size (tracking expended)
    sqlx::query!(
        r#"
        INSERT INTO character_hit_dice (character_id, die_size, expended)
        VALUES ($1, $2, 0)
        ON CONFLICT (character_id, die_size) DO NOTHING
        "#,
        character_id,
        die_size
    )
    .execute(&mut *tx)
    .await?;

    let capstone_hp = super::capstone::apply(&mut tx, character_id, class_id, level_before).await?;
    let feature_bonus = capstone_hp + super::hp_bonus::after_change(&mut tx, character_id).await?;
    let final_hp = sqlx::query!(
        "SELECT max_hp, current_hp FROM characters WHERE id = $1",
        character_id
    )
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    // Grant lineage spells
    super::race_lineage::grant_lineage_spells_for_character(&state.db, character_id).await?;

    // Refetch updated character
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

    let hit_dice_entries = rules::fetch_character_hit_dice(&state.db, character_id).await?;
    let hit_dice_resp = CharacterHitDiceResponse {
        con_modifier,
        dice: hit_dice_entries,
    };

    Ok(LevelUpResponse {
        character,
        class: LevelUpClassInfo {
            class_id,
            level_before,
            level_after,
            subclass_id: final_subclass_id,
            subclass_pending,
        },
        hp_gain: LevelUpHpGain {
            method: method_str,
            base,
            con_modifier,
            gained,
            feature_bonus,
            new_max_hp: final_hp.max_hp,
            new_current_hp: final_hp.current_hp,
        },
        hit_dice: hit_dice_resp,
    })
}
