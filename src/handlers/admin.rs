use crate::{
    db::AppState,
    error::{ErrorResponse, Result},
    importers::full_json_importer,
};
use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};
use serde_json::Value;

#[utoipa::path(
    post,
    path = "/import",
    tag = "admin",
    request_body(content = Value, description = "5etools raw or partial JSON"),
    responses(
        (status = 200, description = "Import process completed successfully"),
        (status = 500, description = "Import error", body = ErrorResponse)
    )
)]
pub async fn trigger_import(
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> Result<impl IntoResponse> {
    let content = serde_json::to_string(&payload).unwrap();

    full_json_importer::import_everything(&state.db, &content)
        .await
        .map_err(|e| crate::error::AppError::Internal(e))?;

    Ok(StatusCode::OK)
}

#[utoipa::path(
    post,
    path = "/import/spell-classes",
    tag = "admin",
    request_body(content = Value, description = "5etools spell classes JSON"),
    responses(
        (status = 200, description = "Import process completed successfully"),
        (status = 500, description = "Import error", body = ErrorResponse)
    )
)]
pub async fn trigger_import_spell_classes(
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> Result<impl IntoResponse> {
    let content = serde_json::to_string(&payload).unwrap();

    full_json_importer::import_spell_classes(&state.db, &content)
        .await
        .map_err(|e| crate::error::AppError::Internal(e))?;

    Ok(StatusCode::OK)
}
