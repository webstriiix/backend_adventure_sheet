use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use utoipa::ToSchema;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ErrorResponse {
    pub error: String,
}

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Not Found: {0}")]
    NotFound(String),
    #[error("Bad Request: {0}")]
    BadRequest(String),
    #[error("Unauthorized")]
    Unauthorized,
    #[error("Forbidden: {0}")]
    Forbidden(String),
    #[error("Conflict: {0}")]
    Conflict(String),
    #[error("Unprocessable: {0}")]
    Unprocessable(String),
    #[error("Database Error: {0}")]
    DatabaseError(#[from] sqlx::Error),
    #[error("Internal Error: {0}")]
    Internal(#[from] anyhow::Error),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message) = match &self {
            AppError::NotFound(msg) => (StatusCode::NOT_FOUND, msg.clone()),
            AppError::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg.clone()),
            AppError::Unauthorized => (StatusCode::UNAUTHORIZED, "Unauthorized".into()),
            AppError::Forbidden(msg) => (StatusCode::FORBIDDEN, msg.clone()),
            AppError::Conflict(msg) => (StatusCode::CONFLICT, msg.clone()),
            AppError::Unprocessable(msg) => (StatusCode::UNPROCESSABLE_ENTITY, msg.clone()),
            AppError::DatabaseError(e) => {
                tracing::error!("DB error: {e}");
                (StatusCode::INTERNAL_SERVER_ERROR, "Database error".into())
            }
            AppError::Internal(e) => {
                tracing::error!("Internal error: {e}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Internal server error".into(),
                )
            }
        };

        (status, Json(ErrorResponse { error: message })).into_response()
    }
}

pub type Result<T> = std::result::Result<T, AppError>;

/// Drop-in replacement for [`axum::Json`] on request bodies.
///
/// Axum's built-in JSON extractor responds to malformed or missing bodies with a
/// plain-text rejection, which contradicts the `{"error": "..."}` contract every
/// handler returns. `ValidatedJson` rejects with [`AppError`] instead, so JSON
/// deserialization failures surface as a documented `422` carrying
/// [`ErrorResponse`].
///
/// Use it for request bodies only; keep `axum::Json` for response types.
#[derive(Debug)]
pub struct ValidatedJson<T>(pub T);

impl<S, T> axum::extract::FromRequest<S> for ValidatedJson<T>
where
    axum::Json<T>:
        axum::extract::FromRequest<S, Rejection = axum::extract::rejection::JsonRejection>,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request(
        req: axum::extract::Request,
        state: &S,
    ) -> std::result::Result<Self, Self::Rejection> {
        let axum::Json(value) = axum::Json::<T>::from_request(req, state)
            .await
            .map_err(|rejection| AppError::Unprocessable(rejection.body_text()))?;
        Ok(Self(value))
    }
}

/// Wraps an inner extractor so its rejections are rendered as [`ErrorResponse`].
///
/// Axum's built-in `Path` and `Query` rejections answer with plain text, which
/// breaks the `{"error": "..."}` contract every handler follows. Wrapping the
/// extractor keeps every rejection JSON-shaped without touching handler bodies.
#[derive(Debug)]
pub struct WithJsonRejection<T>(pub T);

impl<S, T> axum::extract::FromRequestParts<S> for WithJsonRejection<T>
where
    T: axum::extract::FromRequestParts<S> + Send,
    T::Rejection: IntoResponse + Send,
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &S,
    ) -> std::result::Result<Self, Self::Rejection> {
        match T::from_request_parts(parts, state).await {
            Ok(value) => Ok(Self(value)),
            Err(rejection) => Err(jsonify_rejection(rejection.into_response()).await),
        }
    }
}

/// Replaces a plain-text rejection body with `{"error": "..."}`.
async fn jsonify_rejection(response: Response) -> Response {
    let (parts, body) = response.into_parts();
    let status = parts.status;

    let text = axum::body::to_bytes(body, 64 * 1024)
        .await
        .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_string())
        .unwrap_or_default();

    let message = if text.is_empty() || text.starts_with('{') {
        status
            .canonical_reason()
            .unwrap_or("Request rejected")
            .to_string()
    } else {
        text
    };

    (status, Json(ErrorResponse { error: message })).into_response()
}
