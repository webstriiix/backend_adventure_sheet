use crate::error::ValidatedJson;
use crate::{
    db::AppState,
    error::{ErrorResponse, Result},
    importers::full_json_importer,
};
use axum::{extract::State, http::StatusCode, response::IntoResponse};
use serde_json::Value;

#[utoipa::path(
    post,
    path = "/import",
    tag = "admin",
    summary = "Import 5etools raw or partial JSON data",
    security(("adminApiKey" = [])),
    request_body(content = Value, description = "5etools raw or partial JSON"),
    responses(
        (status = 200, description = "Import process completed successfully"),
        (status = 401, description = "Unauthorized: Invalid or missing admin token", body = ErrorResponse),
        (status = 422, description = "Unprocessable: request body is not valid JSON", body = ErrorResponse),
        (status = 500, description = "Import error", body = ErrorResponse)
    )
)]
pub async fn trigger_import(
    State(state): State<AppState>,
    ValidatedJson(payload): ValidatedJson<Value>,
) -> Result<impl IntoResponse> {
    let content = serde_json::to_string(&payload).unwrap();

    full_json_importer::import_everything(&state.db, &content)
        .await
        .map_err(crate::error::AppError::Internal)?;

    Ok(StatusCode::OK)
}

#[utoipa::path(
    post,
    path = "/import/spell-classes",
    tag = "admin",
    summary = "Import 5etools spell classes JSON",
    security(("adminApiKey" = [])),
    request_body(content = Value, description = "5etools spell classes JSON"),
    responses(
        (status = 200, description = "Import process completed successfully"),
        (status = 401, description = "Unauthorized: Invalid or missing admin token", body = ErrorResponse),
        (status = 422, description = "Unprocessable: request body is not valid JSON", body = ErrorResponse),
        (status = 500, description = "Import error", body = ErrorResponse)
    )
)]
pub async fn trigger_import_spell_classes(
    State(state): State<AppState>,
    ValidatedJson(payload): ValidatedJson<Value>,
) -> Result<impl IntoResponse> {
    let content = serde_json::to_string(&payload).unwrap();

    full_json_importer::import_spell_classes(&state.db, &content)
        .await
        .map_err(crate::error::AppError::Internal)?;

    Ok(StatusCode::OK)
}
