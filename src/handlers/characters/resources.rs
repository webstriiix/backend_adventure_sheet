use super::{AuthUser, verify_character_ownership};
use crate::error::ValidatedJson;
use crate::error::WithJsonRejection;
use crate::{
    db::AppState,
    error::{AppError, ErrorResponse, Result},
    models::character::{
        Character, CharacterConcentration, CharacterConditions, CharacterHitDice,
        CharacterHitDiceResponse, CharacterSpellSlot, UpdateCharacterConditions, UpdateHitDice,
        UpdateSpellSlot, parse_condition,
    },
};
use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// ── Resource Tracking ────────────────────────────────────────────────

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateDeathSaves {
    pub successes: Option<i32>,
    pub failures: Option<i32>,
}

// PATCH /characters/:id/death-saves
#[utoipa::path(
    patch,
    path = "/characters/{id}/death-saves",
    tag = "characters",
    summary = "Update death saving throws for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = UpdateDeathSaves,
    responses(
        (status = 200, description = "Death saves updated", body = Character),
        (status = 400, description = "Bad request: invalid input", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_death_saves(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<UpdateDeathSaves>,
) -> Result<Json<Character>> {
    if let Some(s) = payload.successes
        && !(0..=3).contains(&s)
    {
        return Err(AppError::BadRequest(
            "successes must be between 0 and 3".into(),
        ));
    }
    if let Some(f) = payload.failures
        && !(0..=3).contains(&f)
    {
        return Err(AppError::BadRequest(
            "failures must be between 0 and 3".into(),
        ));
    }

    let updated = sqlx::query!(
        r#"
        UPDATE characters SET
            death_saves_successes = COALESCE($1, death_saves_successes),
            death_saves_failures = COALESCE($2, death_saves_failures),
            updated_at = now()
        WHERE id = $3 AND user_id = $4
        RETURNING id
        "#,
        payload.successes,
        payload.failures,
        id,
        user_id
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound("Character not found".into()))?;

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
        updated.id
    )
    .fetch_one(&state.db)
    .await?;

    Ok(Json(character))
}

// GET /characters/:id/conditions
#[utoipa::path(
    get,
    path = "/characters/{id}/conditions",
    tag = "characters",
    summary = "Get active conditions for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "Active conditions", body = CharacterConditions),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_conditions(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<CharacterConditions>> {
    let row = sqlx::query!(
        "SELECT conditions, exhaustion FROM characters WHERE id = $1 AND user_id = $2",
        id,
        user_id
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound("Character not found".into()))?;

    Ok(Json(CharacterConditions {
        conditions: row.conditions,
        exhaustion: row.exhaustion,
    }))
}

// PUT /characters/:id/conditions
#[utoipa::path(
    put,
    path = "/characters/{id}/conditions",
    tag = "characters",
    summary = "Replace active conditions for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = UpdateCharacterConditions,
    responses(
        (status = 200, description = "Active conditions updated", body = CharacterConditions),
        (status = 400, description = "Bad request: unknown condition or invalid exhaustion", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_conditions(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<UpdateCharacterConditions>,
) -> Result<Json<CharacterConditions>> {
    if let Some(ex) = payload.exhaustion
        && !(0..=6).contains(&ex)
    {
        return Err(AppError::BadRequest(
            "exhaustion must be between 0 and 6".into(),
        ));
    }

    let mut normalized = Vec::new();
    for raw in &payload.conditions {
        let canonical = parse_condition(raw).map_err(AppError::BadRequest)?;
        if !normalized.iter().any(|c| c == canonical) {
            normalized.push(canonical.to_string());
        }
    }

    let mut tx = state.db.begin().await?;
    let current_exhaustion = sqlx::query_scalar!(
        "SELECT exhaustion FROM characters WHERE id = $1 AND user_id = $2 FOR UPDATE",
        id,
        user_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound("Character not found".into()))?;

    let final_exhaustion = match payload.exhaustion {
        Some(ex) => {
            if ex > 0 {
                if !normalized.iter().any(|c| c == "Exhaustion") {
                    normalized.push("Exhaustion".to_string());
                }
            } else {
                normalized.retain(|c| c != "Exhaustion");
            }
            ex
        }
        None => {
            if normalized.iter().any(|c| c == "Exhaustion") {
                if current_exhaustion > 0 {
                    current_exhaustion
                } else {
                    1
                }
            } else {
                0
            }
        }
    };

    sqlx::query!(
        r#"
        UPDATE characters SET
            conditions = $1,
            exhaustion = $2,
            updated_at = now()
        WHERE id = $3 AND user_id = $4
        "#,
        &normalized,
        final_exhaustion,
        id,
        user_id
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(Json(CharacterConditions {
        conditions: normalized,
        exhaustion: final_exhaustion,
    }))
}

// GET /characters/:id/concentration
#[utoipa::path(
    get,
    path = "/characters/{id}/concentration",
    tag = "characters",
    summary = "Get active concentration spell for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "Active concentration spell", body = CharacterConcentration),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_concentration(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<CharacterConcentration>> {
    let spell_id = sqlx::query_scalar!(
        "SELECT concentration_spell_id FROM characters WHERE id = $1 AND user_id = $2",
        id,
        user_id
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound("Character not found".into()))?;

    Ok(Json(CharacterConcentration { spell_id }))
}

// PUT /characters/:id/concentration
#[utoipa::path(
    put,
    path = "/characters/{id}/concentration",
    tag = "characters",
    summary = "Set or clear active concentration spell for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = CharacterConcentration,
    responses(
        (status = 200, description = "Active concentration spell updated", body = CharacterConcentration),
        (status = 400, description = "Bad request: unknown spell", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_concentration(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<CharacterConcentration>,
) -> Result<Json<CharacterConcentration>> {
    let exists = sqlx::query_scalar!(
        "SELECT id FROM characters WHERE id = $1 AND user_id = $2",
        id,
        user_id
    )
    .fetch_optional(&state.db)
    .await?;

    if exists.is_none() {
        return Err(AppError::NotFound("Character not found".into()));
    }

    if let Some(sid) = payload.spell_id {
        let spell_exists = sqlx::query_scalar!("SELECT 1 FROM spells WHERE id = $1", sid)
            .fetch_optional(&state.db)
            .await?;
        if spell_exists.is_none() {
            return Err(AppError::BadRequest(format!("unknown spell: {sid}")));
        }
    }

    let spell_id = sqlx::query_scalar!(
        r#"
        UPDATE characters SET
            concentration_spell_id = $1,
            updated_at = now()
        WHERE id = $2 AND user_id = $3
        RETURNING concentration_spell_id
        "#,
        payload.spell_id,
        id,
        user_id
    )
    .fetch_one(&state.db)
    .await?;

    Ok(Json(CharacterConcentration { spell_id }))
}

// GET /characters/:id/spell-slots
#[utoipa::path(
    get,
    path = "/characters/{id}/spell-slots",
    tag = "characters",
    summary = "List all expended spell slots for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "List expended spell slots", body = Vec<CharacterSpellSlot>),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_spell_slots(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Vec<CharacterSpellSlot>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let slots = sqlx::query_as!(
        CharacterSpellSlot,
        r#"
        SELECT character_id, slot_level, expended
        FROM character_spell_slots
        WHERE character_id = $1 AND expended > 0
        ORDER BY slot_level ASC
        "#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(slots))
}

// GET /characters/:id/spell-slots/:level
#[utoipa::path(
    get,
    path = "/characters/{id}/spell-slots/{level}",
    tag = "characters",
    summary = "Get expended spell slot count for a specific level",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("level" = i32, Path, description = "Spell slot level (1-9)")
    ),
    responses(
        (status = 200, description = "Get expended count for specific slot level", body = CharacterSpellSlot),
        (status = 400, description = "Bad request: malformed path parameter", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_spell_slot(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, level)): Path<(Uuid, i32)>,
) -> Result<Json<CharacterSpellSlot>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let slot = sqlx::query_as!(
        CharacterSpellSlot,
        r#"
        SELECT character_id, slot_level, expended
        FROM character_spell_slots
        WHERE character_id = $1 AND slot_level = $2
        "#,
        character_id,
        level
    )
    .fetch_optional(&state.db)
    .await?
    .unwrap_or(CharacterSpellSlot {
        character_id,
        slot_level: level,
        expended: 0,
    });

    Ok(Json(slot))
}

// PATCH /characters/:id/spell-slots/:level
#[utoipa::path(
    patch,
    path = "/characters/{id}/spell-slots/{level}",
    tag = "characters",
    summary = "Update expended spell slot count for a specific level",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("level" = i32, Path, description = "Spell slot level (1-9)")
    ),
    request_body = UpdateSpellSlot,
    responses(
        (status = 200, description = "Updated spell slot expended count", body = CharacterSpellSlot),
        (status = 400, description = "Bad request: expended out of range, or the character has no slots at that level", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_spell_slots(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, level)): Path<(Uuid, i32)>,
    ValidatedJson(payload): ValidatedJson<UpdateSpellSlot>,
) -> Result<Json<CharacterSpellSlot>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    // Validate the expended count against the character's spell slot maximum
    // for that level. When the maximum cannot be computed the check is skipped.
    if let Some(max) = super::spellcasting::max_slots_for_level(&state, character_id, level).await?
    {
        if max <= 0 {
            return Err(AppError::BadRequest(format!(
                "Character has no level {} spell slots",
                level
            )));
        }
        if payload.expended < 0 {
            return Err(AppError::BadRequest("expended cannot be negative".into()));
        }
        if payload.expended > max {
            return Err(AppError::BadRequest(format!(
                "expended cannot exceed the maximum of {} level {} spell slots",
                max, level
            )));
        }
    }

    let row = sqlx::query_as!(
        CharacterSpellSlot,
        r#"
        INSERT INTO character_spell_slots (character_id, slot_level, expended)
        VALUES ($1, $2, $3)
        ON CONFLICT (character_id, slot_level) 
        DO UPDATE SET expended = $3
        RETURNING *
        "#,
        character_id,
        level,
        payload.expended
    )
    .fetch_one(&state.db)
    .await?;

    Ok(Json(row))
}

// GET /characters/:id/hit-dice
#[utoipa::path(
    get,
    path = "/characters/{id}/hit-dice",
    tag = "characters",
    summary = "Get character hit dice breakdown and Constitution modifier",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "Character hit dice information", body = CharacterHitDiceResponse),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_hit_dice(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<CharacterHitDiceResponse>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let con_score = sqlx::query_scalar!(
        "SELECT con FROM characters WHERE id = $1 AND user_id = $2",
        character_id,
        user_id
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Character not found or access denied".into()))?;

    let con_modifier = crate::rules::ability_modifier(con_score);
    let dice = crate::rules::fetch_character_hit_dice(&state.db, character_id).await?;

    Ok(Json(CharacterHitDiceResponse { con_modifier, dice }))
}

// PATCH /characters/:id/hit-dice/:size
#[utoipa::path(
    patch,
    path = "/characters/{id}/hit-dice/{size}",
    tag = "characters",
    summary = "Update hit dice expended count for a specific die size",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("size" = i32, Path, description = "Hit die size (e.g. 6, 8, 10, 12)")
    ),
    request_body = UpdateHitDice,
    responses(
        (status = 200, description = "Updated hit dice expended count", body = CharacterHitDice),
        (status = 400, description = "Bad request: invalid input", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_hit_dice(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, size)): Path<(Uuid, i32)>,
    ValidatedJson(payload): ValidatedJson<UpdateHitDice>,
) -> Result<Json<CharacterHitDice>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    if payload.expended < 0 {
        return Err(AppError::BadRequest("expended cannot be negative".into()));
    }

    // The character may only expend hit dice it actually owns, and never more
    // than the pool granted by its class levels (XPHB: Hit Dice are a resource
    // gained from class levels, not an arbitrary value).
    let hit_dice = crate::rules::fetch_character_hit_dice(&state.db, character_id).await?;
    let entry = hit_dice
        .iter()
        .find(|entry| entry.die_size == size)
        .ok_or_else(|| {
            AppError::BadRequest(format!("Character does not have hit dice of size {}", size))
        })?;

    if payload.expended > entry.total {
        return Err(AppError::BadRequest(format!(
            "expended {} exceeds total {} d{}",
            payload.expended, entry.total, size
        )));
    }

    let row = sqlx::query_as!(
        CharacterHitDice,
        r#"
        INSERT INTO character_hit_dice (character_id, die_size, expended)
        VALUES ($1, $2, $3)
        ON CONFLICT (character_id, die_size) 
        DO UPDATE SET expended = $3
        RETURNING *
        "#,
        character_id,
        size,
        payload.expended
    )
    .fetch_one(&state.db)
    .await?;

    Ok(Json(row))
}

// ── Generic Dynamic Resources ─────────────────────────────────────────

#[derive(Debug, Clone, Copy, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ResourceReset {
    ShortRest,
    LongRest,
}

impl ResourceReset {
    fn as_str(self) -> &'static str {
        match self {
            Self::ShortRest => "short_rest",
            Self::LongRest => "long_rest",
        }
    }
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateResourceUses {
    pub uses_remaining: i32,
    pub reset_on: Option<ResourceReset>,
}

#[derive(Debug, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CharacterResourcePoolRow {
    pub character_id: Uuid,
    pub resource_name: String,
    pub uses_remaining: i32,
    pub reset_on: Option<String>,
}

// GET /characters/:id/resources
#[utoipa::path(
    get,
    path = "/characters/{id}/resources",
    tag = "characters",
    summary = "List all resource pools for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "List character resource pools", body = Vec<CharacterResourcePoolRow>),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_resource_uses(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Vec<CharacterResourcePoolRow>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let rows = sqlx::query_as!(
        CharacterResourcePoolRow,
        r#"
        SELECT character_id, resource_name, uses_remaining, reset_on
        FROM character_resource_pools
        WHERE character_id = $1
        ORDER BY resource_name ASC
        "#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

// PATCH /characters/:id/resources/:resource_name
#[utoipa::path(
    patch,
    path = "/characters/{id}/resources/{resource_name}",
    tag = "characters",
    summary = "Update usage of a named character resource pool",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("resource_name" = String, Path, description = "Resource name (e.g. sorcery_points)")
    ),
    request_body = UpdateResourceUses,
    responses(
        (status = 200, description = "Updated resource pool uses remaining", body = CharacterResourcePoolRow),
        (status = 400, description = "Bad request: invalid input", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character or resource pool not found", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_resource_uses(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, resource_name)): Path<(Uuid, String)>,
    ValidatedJson(payload): ValidatedJson<UpdateResourceUses>,
) -> Result<Json<CharacterResourcePoolRow>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let reset_on = payload.reset_on.map(ResourceReset::as_str);

    let row = sqlx::query_as!(
        CharacterResourcePoolRow,
        r#"
        INSERT INTO character_resource_pools (character_id, resource_name, uses_remaining, reset_on)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (character_id, resource_name)
        DO UPDATE SET
            uses_remaining = EXCLUDED.uses_remaining,
            reset_on = COALESCE(EXCLUDED.reset_on, character_resource_pools.reset_on)
        RETURNING character_id, resource_name, uses_remaining, reset_on
        "#,
        character_id,
        resource_name,
        payload.uses_remaining,
        reset_on
    )
    .fetch_one(&state.db)
    .await?;

    Ok(Json(row))
}
