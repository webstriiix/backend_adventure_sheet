use super::{AuthUser, verify_character_ownership};
use crate::error::{ValidatedJson, WithJsonRejection};
use crate::{
    db::AppState,
    error::{ErrorResponse, Result},
    models::character::WeaponMasteryChoice,
};
use axum::{
    Json,
    extract::{Path, State},
};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct WeaponMasteryItemInput {
    pub mastery_name: String,
    pub source_level: i32,
    #[serde(default)]
    pub grant_key: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct SetWeaponMasteriesRequest {
    pub masteries: Vec<WeaponMasteryItemInput>,
}

// GET /characters/:id/weapon-masteries
#[utoipa::path(
    get,
    path = "/characters/{id}/weapon-masteries",
    tag = "characters",
    summary = "List weapon masteries chosen for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "List of character weapon masteries", body = Vec<WeaponMasteryChoice>),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_weapon_masteries(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Vec<WeaponMasteryChoice>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let rows = sqlx::query_as!(
        WeaponMasteryChoice,
        r#"SELECT id, character_id, mastery_name, source_level, created_at
           FROM character_weapon_masteries
           WHERE character_id = $1
           ORDER BY source_level ASC, id ASC"#,
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

// PUT /characters/:id/weapon-masteries
#[utoipa::path(
    put,
    path = "/characters/{id}/weapon-masteries",
    tag = "characters",
    summary = "Replace weapon masteries for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = SetWeaponMasteriesRequest,
    responses(
        (status = 200, description = "Updated weapon masteries", body = Vec<WeaponMasteryChoice>),
        (status = 400, description = "Bad request", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable entity", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn set_weapon_masteries(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(req): ValidatedJson<SetWeaponMasteriesRequest>,
) -> Result<Json<Vec<WeaponMasteryChoice>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let mut tx = state.db.begin().await?;

    sqlx::query!(
        "DELETE FROM character_weapon_masteries WHERE character_id = $1",
        character_id
    )
    .execute(&mut *tx)
    .await?;

    let mut saved = Vec::with_capacity(req.masteries.len());
    for item in &req.masteries {
        let row = sqlx::query_as!(
            WeaponMasteryChoice,
            r#"
            INSERT INTO character_weapon_masteries (character_id, mastery_name, source_level, grant_key)
            VALUES ($1, $2, $3, $4)
            RETURNING id, character_id, mastery_name, source_level, created_at
            "#,
            character_id,
            item.mastery_name,
            item.source_level,
            item.grant_key
        )
        .fetch_one(&mut *tx)
        .await?;
        saved.push(row);
    }

    tx.commit().await?;
    Ok(Json(saved))
}
