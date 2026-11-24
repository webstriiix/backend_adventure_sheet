use super::{AuthUser, verify_character_ownership};
use crate::error::ValidatedJson;
use crate::error::WithJsonRejection;
use crate::{
    db::AppState,
    error::{AppError, ErrorResponse, Result},
    models::character::{AddClassRequest, Character, CharacterClassInfo, UpdateClassLevelRequest},
};
use axum::{
    Json,
    extract::{Path, State},
};
use tracing;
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
               c.cp, c.sp, c.ep, c.gp, c.pp, c.created_at, c.updated_at, c.languages
        FROM characters c
        LEFT JOIN character_classes cc ON cc.character_id = c.id AND cc.is_primary = true
        WHERE c.id = $1
        "#,
        character_id
    )
    .fetch_one(&mut *tx)
    .await?;

    // Verify Prereqs
    let target_class = sqlx::query!(
        "SELECT multiclass_requirements FROM classes WHERE id = $1",
        payload.class_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound("Class not found".into()))?;

    if let Some(reqs) = target_class.multiclass_requirements {
        let reqs_map: std::collections::HashMap<String, i32> = serde_json::from_value(reqs)
            .map_err(|_| {
                AppError::Internal(anyhow::anyhow!("Failed to parse class requirements"))
            })?;

        for (ability, min_score) in reqs_map {
            let passed = match ability.as_str() {
                "str" => character.str >= min_score,
                "dex" => character.dex >= min_score,
                "con" => character.con >= min_score,
                "int" => character.int >= min_score,
                "wis" => character.wis >= min_score,
                "cha" => character.cha >= min_score,
                _ => true,
            };

            if !passed {
                return Err(AppError::BadRequest(format!(
                    "Does not meet multiclass requirement: {} {}",
                    ability, min_score
                )));
            }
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
               c.cp, c.sp, c.ep, c.gp, c.pp, c.created_at, c.updated_at, c.languages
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

    let result = sqlx::query!(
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
    .execute(&state.db)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(
            "Character does not have this class".into(),
        ));
    }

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
               c.cp, c.sp, c.ep, c.gp, c.pp, c.created_at, c.updated_at, c.languages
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
