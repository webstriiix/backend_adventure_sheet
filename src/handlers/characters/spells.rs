use super::{AuthUser, verify_character_ownership};
use crate::error::ValidatedJson;
use crate::error::WithJsonRejection;
use crate::{
    db::AppState,
    error::{AppError, ErrorResponse, Result},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AddCharacterSpell {
    pub spell_id: i32,
    pub is_prepared: Option<bool>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateCharacterSpell {
    pub is_prepared: bool,
}

#[derive(Debug, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CharacterSpellRow {
    pub character_id: Uuid,
    pub spell_id: i32,
    pub is_prepared: Option<bool>,
}

// GET /characters/:id/spells
#[utoipa::path(
    get,
    path = "/characters/{id}/spells",
    tag = "characters",
    summary = "List all spells known by a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "List character spells", body = Vec<CharacterSpellRow>),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden: character belongs to another user", body = ErrorResponse),
        (status = 404, description = "Character not found", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_character_spells(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Vec<CharacterSpellRow>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let rows = sqlx::query_as!(
        CharacterSpellRow,
        "SELECT * FROM character_spells WHERE character_id = $1",
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

// POST /characters/:id/spells
#[utoipa::path(
    post,
    path = "/characters/{id}/spells",
    tag = "characters",
    summary = "Add a spell to a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = AddCharacterSpell,
    responses(
        (status = 200, description = "Spell added to character", body = CharacterSpellRow),
        (status = 400, description = "Bad request: invalid input", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden: character belongs to another user", body = ErrorResponse),
        (status = 404, description = "Character or spell not found", body = ErrorResponse),
        (status = 409, description = "Conflict: spell already known by character", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn add_character_spell(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<AddCharacterSpell>,
) -> Result<Json<CharacterSpellRow>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let row = sqlx::query_as!(
        CharacterSpellRow,
        r#"
        INSERT INTO character_spells (character_id, spell_id, is_prepared)
        VALUES ($1, $2, $3)
        RETURNING *
        "#,
        character_id,
        payload.spell_id,
        payload.is_prepared.unwrap_or(false),
    )
    .fetch_one(&state.db)
    .await?;

    Ok(Json(row))
}

// PUT /characters/:id/spells/:spell_id
#[utoipa::path(
    put,
    path = "/characters/{id}/spells/{spell_id}",
    tag = "characters",
    summary = "Update a character spell's preparation state or notes",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("spell_id" = i32, Path, description = "Spell ID")
    ),
    request_body = UpdateCharacterSpell,
    responses(
        (status = 200, description = "Spell preparation state updated", body = CharacterSpellRow),
        (status = 400, description = "Bad request: invalid input", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden: character belongs to another user", body = ErrorResponse),
        (status = 404, description = "Character or spell not found", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_character_spell(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, spell_id)): Path<(Uuid, i32)>,
    ValidatedJson(payload): ValidatedJson<UpdateCharacterSpell>,
) -> Result<Json<CharacterSpellRow>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let row = sqlx::query_as!(
        CharacterSpellRow,
        r#"
        UPDATE character_spells SET is_prepared = $1
        WHERE character_id = $2 AND spell_id = $3
        RETURNING *
        "#,
        payload.is_prepared,
        character_id,
        spell_id,
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound("Character spell not found".into()))?;

    Ok(Json(row))
}

// DELETE /characters/:id/spells/:spell_id
#[utoipa::path(
    delete,
    path = "/characters/{id}/spells/{spell_id}",
    tag = "characters",
    summary = "Remove a spell from a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("spell_id" = i32, Path, description = "Spell ID")
    ),
    responses(
        (status = 204, description = "Spell removed from character"),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 403, description = "Forbidden: character belongs to another user", body = ErrorResponse),
        (status = 404, description = "Character or spell not found", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn remove_character_spell(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, spell_id)): Path<(Uuid, i32)>,
) -> Result<StatusCode> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let result = sqlx::query!(
        "DELETE FROM character_spells WHERE character_id = $1 AND spell_id = $2",
        character_id,
        spell_id
    )
    .execute(&state.db)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Character spell not found".into()));
    }

    Ok(StatusCode::NO_CONTENT)
}
