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
pub struct AddCharacterFeat {
    pub feat_id: i32,
    pub chosen_ability: Option<String>,
    pub source_type: Option<String>,
    pub gained_at_level: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant_key: Option<String>,
}

#[derive(Debug, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CharacterFeatRow {
    pub id: i32,
    pub character_id: Uuid,
    pub feat_id: i32,
    pub chosen_ability: Option<String>,
    pub uses_remaining: Option<i32>,
    pub uses_max: Option<i32>,
    pub recharge_on: Option<String>,
    pub source_type: String,
    pub gained_at_level: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant_key: Option<String>,
    /// Spell list this feat grants from (e.g. `Wizard` for Magic Initiate).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spell_list: Option<String>,
}

// GET /characters/:id/feats
#[utoipa::path(
    get,
    path = "/characters/{id}/feats",
    tag = "characters",
    summary = "List feats of a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "List character feats", body = Vec<CharacterFeatRow>),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_character_feats(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Vec<CharacterFeatRow>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let rows = sqlx::query_as!(
        CharacterFeatRow,
        "SELECT * FROM character_feats WHERE character_id = $1",
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

// POST /characters/:id/feats
#[utoipa::path(
    post,
    path = "/characters/{id}/feats",
    tag = "characters",
    summary = "Add a feat to a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = AddCharacterFeat,
    responses(
        (status = 200, description = "Feat added to character", body = CharacterFeatRow),
        (status = 400, description = "Bad request: invalid input", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character or feat not found", body = ErrorResponse),
        (status = 409, description = "Conflict: feat already taken", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn add_character_feat(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<AddCharacterFeat>,
) -> Result<Json<CharacterFeatRow>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let mut tx = state.db.begin().await?;
    super::hp_bonus::before_change(&mut tx, character_id).await?;

    // Look up feat to get uses info
    let feat = sqlx::query!(
        "SELECT has_uses, uses_formula, recharge_on FROM feats WHERE id = $1",
        payload.feat_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound("Feat not found".into()))?;

    let uses_max = if feat.has_uses {
        feat.uses_formula
            .as_ref()
            .and_then(|f| f.parse::<i32>().ok())
    } else {
        None
    };

    let row = sqlx::query_as!(
        CharacterFeatRow,
        r#"
        INSERT INTO character_feats
            (character_id, feat_id, chosen_ability, uses_remaining, uses_max, recharge_on, source_type, gained_at_level, grant_key)
        VALUES ($1, $2, $3, $4, $4, $5, $6, $7, $8)
        RETURNING *
        "#,
        character_id,
        payload.feat_id,
        payload.chosen_ability,
        uses_max,
        feat.recharge_on,
        payload.source_type.as_deref().unwrap_or("level"),
        payload.gained_at_level,
        payload.grant_key,
    )
    .fetch_one(&mut *tx)
    .await?;

    super::hp_bonus::after_change(&mut tx, character_id).await?;
    tx.commit().await?;

    Ok(Json(row))
}

// DELETE /characters/:id/feats/:feat_id
#[utoipa::path(
    delete,
    path = "/characters/{id}/feats/{feat_id}",
    tag = "characters",
    summary = "Remove a feat from a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("feat_id" = i32, Path, description = "Feat ID")
    ),
    responses(
        (status = 204, description = "Character feat removed"),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character or feat not found", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn remove_character_feat(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, feat_id)): Path<(Uuid, i32)>,
) -> Result<StatusCode> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let mut tx = state.db.begin().await?;
    super::hp_bonus::before_change(&mut tx, character_id).await?;

    let result = sqlx::query!(
        "DELETE FROM character_feats WHERE character_id = $1 AND feat_id = $2",
        character_id,
        feat_id
    )
    .execute(&mut *tx)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Character feat not found".into()));
    }

    super::hp_bonus::after_change(&mut tx, character_id).await?;
    tx.commit().await?;

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateFeatureUses {
    pub uses_remaining: i32,
}

// PATCH /characters/:id/features/:feat_id
#[utoipa::path(
    patch,
    path = "/characters/{id}/features/{feat_id}",
    tag = "characters",
    summary = "Update remaining uses of a character feature",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("feat_id" = i32, Path, description = "Feat ID")
    ),
    request_body = UpdateFeatureUses,
    responses(
        (status = 200, description = "Feature uses updated", body = CharacterFeatRow),
        (status = 400, description = "Bad request: invalid input", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character or feat not found", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_feature_uses(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, feat_id)): Path<(Uuid, i32)>,
    ValidatedJson(payload): ValidatedJson<UpdateFeatureUses>,
) -> Result<Json<CharacterFeatRow>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let row = sqlx::query_as!(
        CharacterFeatRow,
        r#"
        UPDATE character_feats SET uses_remaining = $1
        WHERE character_id = $2 AND feat_id = $3
        RETURNING *
        "#,
        payload.uses_remaining,
        character_id,
        feat_id
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound("Character feat not found".into()))?;

    Ok(Json(row))
}
