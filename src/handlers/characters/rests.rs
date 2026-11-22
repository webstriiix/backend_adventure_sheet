use super::{AuthUser, verify_character_ownership};
use crate::error::ValidatedJson;
use crate::error::WithJsonRejection;
use crate::{
    db::AppState,
    error::{ErrorResponse, Result},
    models::character::{Character, ShortRestRequest},
};
use axum::{
    Json,
    extract::{Path, State},
};
use uuid::Uuid;

// POST /characters/:id/short-rest
#[utoipa::path(
    post,
    path = "/characters/{id}/short-rest",
    tag = "characters",
    summary = "Apply a short rest to a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = ShortRestRequest,
    responses(
        (status = 200, description = "Short rest applied; returns updated character", body = Character),
        (status = 400, description = "Bad request: invalid input", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn short_rest(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<ShortRestRequest>,
) -> Result<Json<Character>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let mut tx = state.db.begin().await?;

    // Roll/spend hit dice based on payload
    for (die_size, spent) in payload.hit_dice_spent {
        sqlx::query!(
            r#"
            INSERT INTO character_hit_dice (character_id, die_size, expended)
            VALUES ($1, $2, $3)
            ON CONFLICT (character_id, die_size) 
            DO UPDATE SET expended = character_hit_dice.expended + $3
            "#,
            character_id,
            die_size,
            spent
        )
        .execute(&mut *tx)
        .await?;
    }

    // Refresh Short Rest features
    sqlx::query!(
        r#"
        UPDATE character_feats 
        SET uses_remaining = uses_max 
        WHERE character_id = $1 AND recharge_on = 'short_rest'
        "#,
        character_id
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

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

// POST /characters/:id/long-rest
#[utoipa::path(
    post,
    path = "/characters/{id}/long-rest",
    tag = "characters",
    summary = "Apply a long rest to a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "Long rest applied; returns updated character", body = Character),
        (status = 400, description = "Bad request: character must have at least 1 HP to start a long rest, or malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn long_rest(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Character>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    // D&D rules (XPHB Long Rest): "To start a Long Rest, you must have at least 1 Hit Point."
    let current_hp = sqlx::query_scalar!(
        "SELECT current_hp FROM characters WHERE id = $1",
        character_id
    )
    .fetch_one(&state.db)
    .await?;

    if current_hp < 1 {
        return Err(crate::error::AppError::BadRequest(
            "Character must have at least 1 Hit Point to start a Long Rest".into(),
        ));
    }

    let mut tx = state.db.begin().await?;

    sqlx::query!(
        r#"
        UPDATE characters 
        SET current_hp = max_hp, death_saves_successes = 0, death_saves_failures = 0
        WHERE id = $1
        "#,
        character_id
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!(
        "UPDATE character_spell_slots SET expended = 0 WHERE character_id = $1",
        character_id
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!(
        r#"
        UPDATE character_feats 
        SET uses_remaining = uses_max 
        WHERE character_id = $1 AND (recharge_on = 'long_rest' OR recharge_on = 'short_rest' OR recharge_on = 'dawn')
        "#,
        character_id
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!(
        "UPDATE character_hit_dice SET expended = 0 WHERE character_id = $1",
        character_id
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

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
