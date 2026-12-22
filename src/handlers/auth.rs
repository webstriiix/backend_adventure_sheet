use crate::error::ValidatedJson;
use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};
use serde::{Deserialize, Serialize};
use sqlx::query_as;

use crate::{
    db::AppState,
    error::{AppError, ErrorResponse, Result},
    models::users::User,
    services::auth,
};

#[derive(Deserialize, utoipa::ToSchema)]
pub struct AuthPayload {
    pub username: String,
    pub email: String,
    pub password: String,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct LoginPayload {
    pub email: String,
    pub password: String,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct AuthResponse {
    pub token: String,
    pub user: User,
}

#[utoipa::path(
    post,
    path = "/signup",
    tag = "auth",
    summary = "Register a new user",
    request_body = AuthPayload,
    responses(
        (status = 201, description = "User registered successfully", body = AuthResponse),
        (status = 400, description = "Bad request: invalid input format", body = ErrorResponse),
        (status = 403, description = "Forbidden: signup is closed on this server", body = ErrorResponse),
        (status = 409, description = "Conflict: username or email already exists", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn signup(
    State(state): State<AppState>,
    ValidatedJson(payload): ValidatedJson<AuthPayload>,
) -> Result<impl IntoResponse> {
    if !state.config.enable_signup {
        return Err(AppError::Forbidden(
            "Signup is closed on this server".into(),
        ));
    }

    // 0. Reject clearly malformed credentials before touching the database.
    //    Without this the endpoint happily creates accounts with an empty
    //    username or a password of one character, which the documented 400
    //    response level already promises to refuse.
    let username = payload.username.trim();
    let email = payload.email.trim();

    if username.is_empty() || username.len() > 64 {
        return Err(AppError::BadRequest(
            "username must be 1-64 characters".into(),
        ));
    }
    auth::check_credentials(email, &payload.password).map_err(AppError::BadRequest)?;

    // 1. Check if user exists
    let exists = sqlx::query!(
        "SELECT id FROM users WHERE email = $1 OR username = $2",
        email,
        username
    )
    .fetch_optional(&state.db)
    .await?;

    if exists.is_some() {
        return Err(AppError::Conflict("User already exists".into()));
    }

    // 2. Hash password
    let hash = auth::hash_password(&payload.password)
        .map_err(|e| AppError::Internal(anyhow::anyhow!(e)))?;

    // 3. Create user
    let user = query_as!(
        User,
        r#"
        INSERT INTO users (username, email, password_hash)
        VALUES ($1, $2, $3)
        RETURNING id, username, email, password_hash, created_at
        "#,
        username,
        email,
        hash
    )
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        if let sqlx::Error::Database(ref db_err) = e
            && db_err.is_unique_violation()
        {
            return AppError::Conflict("User already exists".into());
        }
        AppError::DatabaseError(e)
    })?;

    // 4. Generate token
    let token = auth::create_token(user.id, &state.config.jwt_secret)
        .map_err(|e| AppError::Internal(anyhow::anyhow!(e)))?;

    Ok((StatusCode::CREATED, Json(AuthResponse { token, user })))
}

#[utoipa::path(
    post,
    path = "/login",
    tag = "auth",
    summary = "Authenticate user and obtain JWT token",
    request_body = LoginPayload,
    responses(
        (status = 200, description = "Login successful", body = AuthResponse),
        (status = 401, description = "Unauthorized: invalid credentials", body = ErrorResponse),
        (status = 422, description = "Unprocessable: JSON deserialization failed"),
        (status = 500, description = "Internal server error", body = ErrorResponse)
    )
)]
pub async fn login(
    State(state): State<AppState>,
    ValidatedJson(payload): ValidatedJson<LoginPayload>,
) -> Result<impl IntoResponse> {
    // 1. Find user
    let user = query_as!(User, "SELECT * FROM users WHERE email = $1", payload.email)
        .fetch_optional(&state.db)
        .await?
        .ok_or(AppError::Unauthorized)?;

    // 2. Verify password
    if !auth::verify_password(&payload.password, &user.password_hash) {
        return Err(AppError::Unauthorized);
    }

    // The password of the seeded test account is public, so a private server
    // must not accept it, even after a copied database brought it along.
    if !state.config.enable_signup && user.password_hash == auth::SEEDED_TEST_HASH {
        tracing::warn!("Refused a login with the public test password");
        return Err(AppError::Unauthorized);
    }

    // 3. Generate token
    let token = auth::create_token(user.id, &state.config.jwt_secret)
        .map_err(|e| AppError::Internal(anyhow::anyhow!(e)))?;

    Ok(Json(AuthResponse { token, user }))
}
