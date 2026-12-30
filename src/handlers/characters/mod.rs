pub mod actions;
pub mod asi;
pub mod capstone;
pub mod class_shrink;
pub mod classes;
pub mod combat;
pub mod core;
pub mod feats;
pub mod hp_bonus;
pub mod inventory;
pub mod optional_features;
pub mod proficiencies;
pub mod progression;
pub mod race_lineage;
pub mod race_options;
pub mod resources;
pub mod rests;
pub mod spellcasting;
pub mod spells;
pub mod weapon_masteries;

pub use actions::*;
pub use asi::*;
pub use class_shrink::*;
pub use classes::*;
pub use combat::*;
pub use core::*;
pub use feats::*;
pub use inventory::*;
pub use optional_features::*;
pub use proficiencies::*;
pub use progression::*;
pub use race_lineage::*;
pub use race_options::*;
pub use resources::*;
pub use rests::*;
pub use spellcasting::*;
pub use spells::*;
pub use weapon_masteries::*;

use crate::{
    db::AppState,
    error::{AppError, Result},
    services::auth,
};
use axum::{
    extract::FromRequestParts,
    http::{HeaderMap, request::Parts},
};
use sqlx::PgPool;
use uuid::Uuid;

/// Extracted, already-authenticated user id. Any character handler that takes
/// this parameter requires a valid `Authorization: Bearer <token>` header;
/// extraction fails with 401 before the handler body runs.
#[derive(Debug, Clone, Copy)]
pub struct AuthUser(pub Uuid);

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> std::result::Result<Self, Self::Rejection> {
        let user_id = extract_user_id(&parts.headers, &state.config.jwt_secret)?;
        Ok(Self(user_id))
    }
}

/// Shared bearer-token parsing used by AuthUser extraction.
pub(crate) fn extract_user_id(headers: &HeaderMap, secret: &str) -> Result<Uuid> {
    let auth_header = headers
        .get("Authorization")
        .and_then(|h| h.to_str().ok())
        .ok_or(AppError::Unauthorized)?;

    let token = auth_header
        .strip_prefix("Bearer ")
        .ok_or(AppError::Unauthorized)?;

    let claims = auth::decode_token(token, secret).map_err(|_| AppError::Unauthorized)?;

    Uuid::parse_str(&claims.sub).map_err(|_| AppError::Unauthorized)
}

pub(super) async fn verify_character_ownership(
    pool: &PgPool,
    character_id: Uuid,
    user_id: Uuid,
) -> Result<()> {
    let exists = sqlx::query!(
        "SELECT id FROM characters WHERE id = $1 AND user_id = $2",
        character_id,
        user_id
    )
    .fetch_optional(pool)
    .await?;

    if exists.is_none() {
        return Err(AppError::NotFound(
            "Character not found or access denied".into(),
        ));
    }
    Ok(())
}
