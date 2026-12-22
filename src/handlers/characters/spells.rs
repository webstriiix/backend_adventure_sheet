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

/// Source types a character spell row can come from.
pub const SPELL_SOURCE_TYPES: [&str; 6] = [
    "class",
    "subclass",
    "feat",
    "species",
    "manual",
    "optional_feature",
];

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AddCharacterSpell {
    pub spell_id: i32,
    pub is_prepared: Option<bool>,
    /// One of `class`, `subclass`, `feat`, `species`, `manual`, `optional_feature`.
    /// Defaults to `manual`.
    pub source_type: Option<String>,
    pub source_class_id: Option<i32>,
    pub source_feat_id: Option<i32>,
    /// Required for `optional_feature`: a class option the character has picked.
    /// The spell gets that option's class and goes away with the option.
    pub source_optional_feature_id: Option<i32>,
    pub in_spellbook: Option<bool>,
    pub always_prepared: Option<bool>,
    /// Feat sources only: the spell list the feat grants from (e.g. `Wizard`).
    /// Stored on the character's feat row when that row has no list yet.
    pub spell_list: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateCharacterSpell {
    pub is_prepared: bool,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateCharacterSpellEntry {
    pub is_prepared: Option<bool>,
    pub in_spellbook: Option<bool>,
}

#[derive(Debug, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CharacterSpellRow {
    pub id: i64,
    pub character_id: Uuid,
    pub spell_id: i32,
    pub is_prepared: Option<bool>,
    pub source_type: String,
    pub source_class_id: Option<i32>,
    pub source_feat_id: Option<i32>,
    pub source_optional_feature_id: Option<i32>,
    pub in_spellbook: bool,
    pub always_prepared: bool,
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
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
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
        r#"
        SELECT id, character_id, spell_id, is_prepared, source_type, source_class_id,
               source_feat_id, source_optional_feature_id, in_spellbook, always_prepared
        FROM character_spells
        WHERE character_id = $1
        ORDER BY id
        "#,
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

    let source_type = payload
        .source_type
        .clone()
        .unwrap_or_else(|| "manual".into());
    if !SPELL_SOURCE_TYPES.contains(&source_type.as_str()) {
        return Err(AppError::BadRequest(format!(
            "source_type must be one of: {}",
            SPELL_SOURCE_TYPES.join(", ")
        )));
    }

    let mut tx = state.db.begin().await?;

    let (source_class_id, source_optional_feature_id) = if source_type == "optional_feature" {
        let option_id = payload.source_optional_feature_id.ok_or_else(|| {
            AppError::BadRequest("optional_feature needs source_optional_feature_id".into())
        })?;
        let class_id: Option<i32> = sqlx::query_scalar(
            "SELECT class_id FROM character_optional_features
             WHERE character_id = $1 AND optional_feature_id = $2",
        )
        .bind(character_id)
        .bind(option_id)
        .fetch_optional(&mut *tx)
        .await?;
        let class_id = class_id.ok_or_else(|| {
            AppError::BadRequest(format!(
                "Character does not have optional feature {option_id}"
            ))
        })?;
        (Some(class_id), Some(option_id))
    } else {
        (payload.source_class_id, None)
    };

    // A feat source can name the spell list it grants from; keep the first one given.
    if source_type == "feat"
        && let (Some(feat_id), Some(list)) = (payload.source_feat_id, payload.spell_list.as_ref())
    {
        sqlx::query!(
            r#"
            UPDATE character_feats SET spell_list = $1
            WHERE character_id = $2 AND feat_id = $3 AND spell_list IS NULL
            "#,
            list,
            character_id,
            feat_id
        )
        .execute(&mut *tx)
        .await?;
    }

    let row = sqlx::query_as!(
        CharacterSpellRow,
        r#"
        INSERT INTO character_spells
            (character_id, spell_id, is_prepared, source_type, source_class_id,
             source_feat_id, in_spellbook, always_prepared, source_optional_feature_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        ON CONFLICT (character_id, spell_id, source_type,
                     (COALESCE(source_class_id, 0)), (COALESCE(source_feat_id, 0)),
                     (COALESCE(source_optional_feature_id, 0)))
        DO UPDATE SET is_prepared = EXCLUDED.is_prepared,
                      in_spellbook = EXCLUDED.in_spellbook,
                      always_prepared = EXCLUDED.always_prepared
        RETURNING id, character_id, spell_id, is_prepared, source_type, source_class_id,
                  source_feat_id, source_optional_feature_id, in_spellbook, always_prepared
        "#,
        character_id,
        payload.spell_id,
        payload.is_prepared.unwrap_or(false),
        source_type,
        source_class_id,
        payload.source_feat_id,
        payload.in_spellbook.unwrap_or(false),
        payload.always_prepared.unwrap_or(false),
        source_optional_feature_id,
    )
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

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
        RETURNING id, character_id, spell_id, is_prepared, source_type, source_class_id,
                  source_feat_id, source_optional_feature_id, in_spellbook, always_prepared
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

// PATCH /characters/:id/spell-entries/:entry_id
#[utoipa::path(
    patch,
    path = "/characters/{id}/spell-entries/{entry_id}",
    tag = "characters",
    summary = "Update one spell entry (one source of a spell) of a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("entry_id" = i64, Path, description = "Character spell entry ID")
    ),
    request_body = UpdateCharacterSpellEntry,
    responses(
        (status = 200, description = "Spell entry updated", body = CharacterSpellRow),
        (status = 400, description = "Bad request: invalid input", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character or spell entry not found", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_character_spell_entry(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, entry_id)): Path<(Uuid, i64)>,
    ValidatedJson(payload): ValidatedJson<UpdateCharacterSpellEntry>,
) -> Result<Json<CharacterSpellRow>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let row = sqlx::query_as!(
        CharacterSpellRow,
        r#"
        UPDATE character_spells
        SET is_prepared = COALESCE($1, is_prepared),
            in_spellbook = COALESCE($2, in_spellbook)
        WHERE id = $3 AND character_id = $4
        RETURNING id, character_id, spell_id, is_prepared, source_type, source_class_id,
                  source_feat_id, source_optional_feature_id, in_spellbook, always_prepared
        "#,
        payload.is_prepared,
        payload.in_spellbook,
        entry_id,
        character_id,
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound("Character spell entry not found".into()))?;

    Ok(Json(row))
}

// DELETE /characters/:id/spell-entries/:entry_id
#[utoipa::path(
    delete,
    path = "/characters/{id}/spell-entries/{entry_id}",
    tag = "characters",
    summary = "Remove one spell entry (one source of a spell) from a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("entry_id" = i64, Path, description = "Character spell entry ID")
    ),
    responses(
        (status = 204, description = "Spell entry removed"),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character or spell entry not found", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn remove_character_spell_entry(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, entry_id)): Path<(Uuid, i64)>,
) -> Result<StatusCode> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let result = sqlx::query!(
        "DELETE FROM character_spells WHERE id = $1 AND character_id = $2",
        entry_id,
        character_id
    )
    .execute(&state.db)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Character spell entry not found".into()));
    }

    Ok(StatusCode::NO_CONTENT)
}
