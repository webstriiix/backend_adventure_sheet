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

// Valid categories for character proficiencies (supports D&D 2024 tools)
pub const VALID_PROFICIENCY_CATEGORIES: [&str; 5] =
    ["saving_throw", "skill", "tool", "armor", "weapon"];
pub const VALID_PROFICIENCY_SOURCES: [&str; 5] =
    ["class", "background", "species", "feat", "manual"];
pub const STANDARD_SKILL_NAMES: [&str; 18] = [
    "acrobatics",
    "animal handling",
    "arcana",
    "athletics",
    "deception",
    "history",
    "insight",
    "intimidation",
    "investigation",
    "medicine",
    "nature",
    "perception",
    "performance",
    "persuasion",
    "religion",
    "sleight of hand",
    "stealth",
    "survival",
];

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CharacterProficiencyRow {
    pub id: i32,
    pub character_id: Uuid,
    pub category: String,
    pub name: String,
    pub proficiency_type: String,
    pub source: String,
}

#[derive(Debug, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AddCharacterProficiency {
    pub category: String,
    pub name: String,
    pub proficiency_type: Option<String>,
    pub source: Option<String>,
    /// Grant key of the feature choice that produced this proficiency (optional).
    #[serde(default)]
    pub grant_key: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct UpdateCharacterProficiency {
    pub proficiency_type: String,
}

fn normalize_grant_key(raw: Option<&str>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Insert or upsert a proficiency, recording which feature choice granted it.
///
/// - `proficiency` rows store the key in `grant_key`.
/// - `expertise` rows store it in `expertise_grant_key`. An upgrade from proficiency to
///   expertise keeps the existing `grant_key` (the proficiency slot stays filled).
/// - Existing non-null keys are never overwritten with NULL.
async fn upsert_proficiency(
    pool: &sqlx::PgPool,
    character_id: Uuid,
    category: &str,
    name: &str,
    prof_type: &str,
    source: &str,
    grant_key: Option<&str>,
) -> Result<CharacterProficiencyRow> {
    let row = sqlx::query_as!(
        CharacterProficiencyRow,
        r#"
        INSERT INTO character_proficiencies
            (character_id, category, name, proficiency_type, source, grant_key, expertise_grant_key)
        VALUES (
            $1, $2, $3, $4::text, $5,
            CASE WHEN $4::text = 'proficiency' THEN $6::text ELSE NULL END,
            CASE WHEN $4::text = 'expertise' THEN $6::text ELSE NULL END
        )
        ON CONFLICT (character_id, category, name)
        DO UPDATE SET
            proficiency_type = EXCLUDED.proficiency_type,
            source = EXCLUDED.source,
            grant_key = CASE
                WHEN EXCLUDED.proficiency_type = 'proficiency'
                    THEN COALESCE(EXCLUDED.grant_key, character_proficiencies.grant_key)
                ELSE character_proficiencies.grant_key
            END,
            expertise_grant_key = CASE
                WHEN EXCLUDED.proficiency_type = 'expertise'
                    THEN COALESCE(EXCLUDED.expertise_grant_key, character_proficiencies.expertise_grant_key)
                ELSE character_proficiencies.expertise_grant_key
            END
        RETURNING id, character_id, category, name, proficiency_type, source
        "#,
        character_id,
        category,
        name,
        prof_type,
        source,
        grant_key,
    )
    .fetch_one(pool)
    .await?;

    Ok(row)
}

// GET /characters/:id/proficiencies
#[utoipa::path(
    get,
    path = "/characters/{id}/proficiencies",
    tag = "characters",
    summary = "List all proficiencies of a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "List character proficiencies", body = Vec<CharacterProficiencyRow>),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_character_proficiencies(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Vec<CharacterProficiencyRow>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let rows = sqlx::query_as!(
        CharacterProficiencyRow,
        "SELECT id, character_id, category, name, proficiency_type, source FROM character_proficiencies WHERE character_id = $1 ORDER BY category, name",
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(rows))
}

// POST /characters/:id/proficiencies
#[utoipa::path(
    post,
    path = "/characters/{id}/proficiencies",
    tag = "characters",
    summary = "Add a proficiency to a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = AddCharacterProficiency,
    responses(
        (status = 200, description = "Proficiency added or updated", body = CharacterProficiencyRow),
        (status = 400, description = "Invalid category, name, or proficiency type", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 409, description = "Duplicate skill requires replacement", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn add_character_proficiency(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payload): ValidatedJson<AddCharacterProficiency>,
) -> Result<Json<CharacterProficiencyRow>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let category = payload.category.trim().to_lowercase();
    let name = payload.name.trim().to_lowercase();
    let mut prof_type = payload
        .proficiency_type
        .as_deref()
        .unwrap_or("proficiency")
        .trim()
        .to_lowercase();
    if prof_type == "proficient" {
        prof_type = "proficiency".to_string();
    }
    let source = payload
        .source
        .as_deref()
        .unwrap_or("manual")
        .trim()
        .to_lowercase();
    let grant_key = normalize_grant_key(payload.grant_key.as_deref());

    if !VALID_PROFICIENCY_CATEGORIES.contains(&category.as_str()) {
        return Err(AppError::BadRequest(
            "category must be 'saving_throw', 'skill', 'tool', 'armor', or 'weapon'".into(),
        ));
    }

    if name.is_empty() {
        return Err(AppError::BadRequest("name must not be empty".into()));
    }

    if category == "skill" && !STANDARD_SKILL_NAMES.contains(&name.as_str()) {
        return Err(AppError::BadRequest(format!(
            "Invalid skill '{}': must be one of the 18 standard skills",
            payload.name
        )));
    }

    if !VALID_PROFICIENCY_SOURCES.contains(&source.as_str()) {
        return Err(AppError::BadRequest(
            "source must be 'class', 'background', 'species', 'feat', or 'manual'".into(),
        ));
    }

    if prof_type != "proficiency" && prof_type != "expertise" {
        return Err(AppError::BadRequest(
            "proficiency_type must be 'proficiency' or 'expertise'".into(),
        ));
    }

    // === 2024 REPLACEMENT VALIDATION: Check for duplicate skill ===
    if category == "skill" {
        let existing = sqlx::query!(
            "SELECT id, name, proficiency_type FROM character_proficiencies \
                 WHERE character_id = $1 AND category = 'skill' AND lower(name) = lower($2)",
            character_id,
            &name
        )
        .fetch_optional(&state.db)
        .await?;

        if let Some(existing_row) = existing {
            // Direct upgrade to expertise is allowed even if already proficient
            if existing_row.proficiency_type == "proficiency" && prof_type == "expertise" {
                tracing::info!(
                    "Upgrading skill '{}' to expertise for character {}",
                    name,
                    character_id
                );
            } else {
                return Err(AppError::Conflict(format!(
                    "DUPLICATE_SKILL_REPLACEMENT_REQUIRED: Skill '{}' is already known (type: {}). Pick another skill as a replacement per the 2024 rules.",
                    existing_row.name, existing_row.proficiency_type
                )));
            }
        }
    }

    let row = upsert_proficiency(
        &state.db,
        character_id,
        &category,
        &name,
        &prof_type,
        &source,
        grant_key.as_deref(),
    )
    .await?;

    Ok(Json(row))
}

// GET /characters/:id/proficiencies/skills
#[utoipa::path(
    get,
    path = "/characters/{id}/proficiencies/skills",
    tag = "characters",
    summary = "List only learned skill names for a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    responses(
        (status = 200, description = "List learned skill names", body = Vec<String>),
        (status = 400, description = "Bad request: malformed UUID", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn list_character_skills_only(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
) -> Result<Json<Vec<String>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let skills = sqlx::query_scalar!(
        "SELECT lower(name) as \"name!\" FROM character_proficiencies \
         WHERE character_id = $1 AND category = 'skill' \
         ORDER BY name",
        character_id
    )
    .fetch_all(&state.db)
    .await?;

    Ok(Json(skills))
}

// POST /characters/:id/proficiencies/batch
#[utoipa::path(
    post,
    path = "/characters/{id}/proficiencies/batch",
    tag = "characters",
    summary = "Add multiple proficiencies to a character in one request",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID")
    ),
    request_body = Vec<AddCharacterProficiency>,
    responses(
        (status = 200, description = "Batch proficiencies processed", body = Vec<CharacterProficiencyRow>),
        (status = 400, description = "Bad request: invalid input", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Character not found, or it belongs to another user", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn add_character_proficiencies_batch(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    WithJsonRejection(Path(character_id)): WithJsonRejection<Path<Uuid>>,
    ValidatedJson(payloads): ValidatedJson<Vec<AddCharacterProficiency>>,
) -> Result<Json<Vec<CharacterProficiencyRow>>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let mut results = Vec::new();

    for payload in payloads {
        let category = payload.category.trim().to_lowercase();
        let name = payload.name.trim().to_lowercase();
        let mut prof_type = payload
            .proficiency_type
            .as_deref()
            .unwrap_or("proficiency")
            .trim()
            .to_lowercase();
        if prof_type == "proficient" {
            prof_type = "proficiency".to_string();
        }
        let source = payload
            .source
            .as_deref()
            .unwrap_or("manual")
            .trim()
            .to_lowercase();
        let grant_key = normalize_grant_key(payload.grant_key.as_deref());

        // Validate input
        // Check category is valid
        if !VALID_PROFICIENCY_CATEGORIES.contains(&category.as_str()) {
            continue;
        }

        if name.is_empty() {
            continue;
        }

        if category == "skill" && !STANDARD_SKILL_NAMES.contains(&name.as_str()) {
            continue;
        }

        if !VALID_PROFICIENCY_SOURCES.contains(&source.as_str()) {
            continue;
        }

        if prof_type != "proficiency" && prof_type != "expertise" {
            continue;
        }

        // Allow direct upgrade to expertise even if already exists; skip other duplicates
        if category == "skill" {
            let existing = sqlx::query!(
                "SELECT id, proficiency_type FROM character_proficiencies \
                 WHERE character_id = $1 AND category = 'skill' AND lower(name) = lower($2)",
                character_id,
                &name
            )
            .fetch_optional(&state.db)
            .await?;

            if let Some(existing_row) = existing {
                if existing_row.proficiency_type == "proficiency" && prof_type == "expertise" {
                    // upgrade allowed!
                } else {
                    continue;
                }
            }
        }

        let row = upsert_proficiency(
            &state.db,
            character_id,
            &category,
            &name,
            &prof_type,
            &source,
            grant_key.as_deref(),
        )
        .await?;

        results.push(row);
    }

    Ok(Json(results))
}

// PATCH /characters/:id/proficiencies/:prof_id
#[utoipa::path(
    patch,
    path = "/characters/{id}/proficiencies/{prof_id}",
    tag = "characters",
    summary = "Update a character proficiency",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("prof_id" = i32, Path, description = "Proficiency ID")
    ),
    request_body = UpdateCharacterProficiency,
    responses(
        (status = 200, description = "Proficiency updated", body = CharacterProficiencyRow),
        (status = 400, description = "Invalid proficiency type", body = ErrorResponse),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Proficiency not found", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn update_character_proficiency(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, prof_id)): Path<(Uuid, i32)>,
    ValidatedJson(payload): ValidatedJson<UpdateCharacterProficiency>,
) -> Result<Json<CharacterProficiencyRow>> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let prof_type = payload.proficiency_type.trim().to_lowercase();

    if prof_type != "proficiency" && prof_type != "expertise" {
        return Err(AppError::BadRequest(
            "proficiency_type must be 'proficiency' or 'expertise'".into(),
        ));
    }

    let row = sqlx::query_as!(
        CharacterProficiencyRow,
        r#"
        UPDATE character_proficiencies SET proficiency_type = $1
        WHERE id = $2 AND character_id = $3
        RETURNING id, character_id, category, name, proficiency_type, source
        "#,
        prof_type,
        prof_id,
        character_id,
    )
    .fetch_optional(&state.db)
    .await?
    .ok_or(AppError::NotFound("Character proficiency not found".into()))?;

    Ok(Json(row))
}

// DELETE /characters/:id/proficiencies/:prof_id
#[utoipa::path(
    delete,
    path = "/characters/{id}/proficiencies/{prof_id}",
    tag = "characters",
    summary = "Remove a proficiency from a character",
    security(("bearerAuth" = [])),
    params(
        ("id" = Uuid, Path, description = "Character UUID"),
        ("prof_id" = i32, Path, description = "Proficiency ID")
    ),
    responses(
        (status = 204, description = "Proficiency removed"),
        (status = 401, description = "Unauthorized", body = ErrorResponse),
        (status = 404, description = "Proficiency not found", body = ErrorResponse),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn remove_character_proficiency(
    State(state): State<AppState>,
    AuthUser(user_id): AuthUser,
    Path((character_id, prof_id)): Path<(Uuid, i32)>,
) -> Result<StatusCode> {
    verify_character_ownership(&state.db, character_id, user_id).await?;

    let result = sqlx::query!(
        "DELETE FROM character_proficiencies WHERE id = $1 AND character_id = $2",
        prof_id,
        character_id,
    )
    .execute(&state.db)
    .await?;

    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Character proficiency not found".into()));
    }

    Ok(StatusCode::NO_CONTENT)
}
