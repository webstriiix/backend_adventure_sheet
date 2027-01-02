// Class options picked for a character (Eldritch Invocations, Metamagic, ...).
//
// Queries on `character_optional_features` are checked at run time, not by the
// `query!` macros: the server creates the table itself when it starts, so it
// must compile against a database that does not have the table yet.

use super::{AuthUser, verify_character_ownership};
use crate::error::{ValidatedJson, WithJsonRejection};
use crate::{
    db::AppState,
    error::{AppError, ErrorResponse, Result},
};
use axum::{
    Json,
    extract::{Path, State},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Debug, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CharacterOptionalFeature {
    pub optional_feature_id: i32,
    pub name: String,
    pub source_slug: String,
    pub feature_type: String,
    pub entries: Value,
    pub class_id: i32,
    pub gained_at_level: i32,
    pub choice: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct OptionalFeaturePick {
    pub optional_feature_id: i32,
    /// Class that granted the pick. The character must have it.
    pub class_id: i32,
    /// Level of that class at which the pick was gained.
    pub gained_at_level: i32,
    /// Optional choice text when the same option can be picked multiple times.
    #[serde(default)]
    pub choice: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct SetOptionalFeaturesRequest {
    pub features: Vec<OptionalFeaturePick>,
}

async fn fetch_optional_features(
    executor: impl sqlx::PgExecutor<'_>,
    character_id: Uuid,
) -> Result<Vec<CharacterOptionalFeature>> {
    let rows = sqlx::query_as::<_, CharacterOptionalFeature>(
        r#"
        SELECT cof.optional_feature_id, of.name, src.slug AS source_slug,
               of.feature_type, of.entries, cof.class_id, cof.gained_at_level, cof.choice
        FROM character_optional_features cof
        JOIN optional_features of ON of.id = cof.optional_feature_id
        JOIN sources src ON src.id = of.source_id
        WHERE cof.character_id = $1
        ORDER BY cof.class_id, cof.gained_at_level, of.name, cof.choice NULLS FIRST
        "#,
    )
    .bind(character_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// Remove the spells of class options the character no longer has, and return
/// their names. The same spell from another source is a row of its own.
pub(super) async fn drop_spells_of_lost_options(
    executor: impl sqlx::PgExecutor<'_>,
    character_id: Uuid,
) -> Result<Vec<String>> {
    let names = sqlx::query_scalar(
        r#"
        DELETE FROM character_spells cs
        USING spells s
        WHERE s.id = cs.spell_id AND cs.character_id = $1
          AND cs.source_type = 'optional_feature'
          AND NOT EXISTS (
              SELECT 1 FROM character_optional_features cof
              WHERE cof.character_id = cs.character_id
                AND cof.optional_feature_id = cs.source_optional_feature_id
          )
        RETURNING s.name
        "#,
    )
    .bind(character_id)
    .fetch_all(executor)
    .await?;
    Ok(names)
}

// GET /characters/:id/optional-features
#[utoipa::path(
    get,
    path = "/characters/{id}/optional-features",
    tag = "characters",
    summary = "List the class options picked for a character (invocations, metamagic)",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "Picked class options", body = Vec<CharacterOptionalFeature>),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn get_character_optional_features(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Vec<CharacterOptionalFeature>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;
    Ok(Json(
        fetch_optional_features(&state.db, character_id).await?,
    ))
}

// PUT /characters/:id/optional-features
#[utoipa::path(
    put,
    path = "/characters/{id}/optional-features",
    tag = "characters",
    summary = "Replace the class options picked for a character; spells of dropped options go too",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = SetOptionalFeaturesRequest,
    responses(
        (status = 200, description = "Updated class options", body = Vec<CharacterOptionalFeature>),
        (status = 400, description = "Bad request: duplicate pick, or a class level the character does not have", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character or optional feature not found", body = ErrorResponse),
        (status = 422, description = "Unprocessable entity", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn set_character_optional_features(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(req): ValidatedJson<SetOptionalFeaturesRequest>,
) -> Result<Json<Vec<CharacterOptionalFeature>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let mut tx = state.db.begin().await?;

    let classes = sqlx::query!(
        "SELECT class_id, level FROM character_classes WHERE character_id = $1",
        character_id
    )
    .fetch_all(&mut *tx)
    .await?;

    let mut seen = HashSet::new();
    let mut normalized_choices = Vec::with_capacity(req.features.len());
    for pick in &req.features {
        let normalized_choice = pick
            .choice
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if normalized_choice
            .as_ref()
            .is_some_and(|s| s.chars().count() > 100)
        {
            return Err(AppError::BadRequest("choice is too long".into()));
        }
        let dedup_key = (
            pick.optional_feature_id,
            normalized_choice
                .as_deref()
                .map(str::to_lowercase)
                .unwrap_or_default(),
        );
        if !seen.insert(dedup_key) {
            return Err(AppError::BadRequest(format!(
                "Optional feature {} is picked more than once",
                pick.optional_feature_id
            )));
        }
        let has_level = classes
            .iter()
            .any(|c| c.class_id == pick.class_id && (1..=c.level).contains(&pick.gained_at_level));
        if !has_level {
            return Err(AppError::BadRequest(format!(
                "Character does not have level {} of class {}",
                pick.gained_at_level, pick.class_id
            )));
        }
        normalized_choices.push(normalized_choice);
    }

    sqlx::query("DELETE FROM character_optional_features WHERE character_id = $1")
        .bind(character_id)
        .execute(&mut *tx)
        .await?;

    for (pick, choice) in req.features.iter().zip(normalized_choices) {
        let inserted = sqlx::query(
            r#"
            INSERT INTO character_optional_features
                (character_id, optional_feature_id, class_id, gained_at_level, choice)
            SELECT $1, id, $3, $4, $5 FROM optional_features WHERE id = $2
            "#,
        )
        .bind(character_id)
        .bind(pick.optional_feature_id)
        .bind(pick.class_id)
        .bind(pick.gained_at_level)
        .bind(choice)
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() == 0 {
            return Err(AppError::NotFound(format!(
                "Optional feature {} not found",
                pick.optional_feature_id
            )));
        }
    }

    drop_spells_of_lost_options(&mut *tx, character_id).await?;

    let saved = fetch_optional_features(&mut *tx, character_id).await?;
    tx.commit().await?;
    Ok(Json(saved))
}
