mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::{TEST_JWT_SECRET, TestApp, bearer, create_test_character, create_test_user};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

/// `(class_id, level, is_primary)` of every class, ordered by class id.
async fn classes(pool: &PgPool, character_id: Uuid) -> Vec<(i32, i32, bool)> {
    sqlx::query_as(
        "SELECT class_id, level, is_primary FROM character_classes WHERE character_id = $1 ORDER BY class_id",
    )
    .bind(character_id)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// PUT the character with 0 XP and the given extra fields.
async fn put(app: &TestApp, token: &str, character_id: Uuid, extra: Value) {
    let mut payload = json!({
        "name": "Hero", "experience_pts": 0,
        "str": 10, "dex": 10, "con": 10, "int": 10, "wis": 10, "cha": 10,
        "max_hp": 40, "current_hp": 40, "temp_hp": 0
    });
    payload
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let request = Request::builder()
        .method("PUT")
        .uri(format!("/characters/{character_id}"))
        .header("authorization", bearer(token))
        .header("content-type", "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[sqlx::test(migrations = "./migrations")]
async fn update_keeps_existing_class_levels_and_can_still_change_class(pool: PgPool) {
    let app = TestApp::new(pool);
    let source = common::seed_source(&app.pool, "XPHB", "2024").await;
    let wizard = common::seed_class(&app.pool, "Wizard", source).await;
    let fighter = common::seed_class(&app.pool, "Fighter", source).await;
    let rogue = common::seed_class(&app.pool, "Rogue", source).await;
    let (user_id, token) = create_test_user(&app.pool, "keep_level", TEST_JWT_SECRET).await;
    let id = create_test_character(&app.pool, user_id, "Hero").await;
    sqlx::query("DELETE FROM character_classes WHERE character_id = $1")
        .bind(id)
        .execute(&app.pool)
        .await
        .unwrap();
    for (class_id, level, is_primary) in [(wizard, 5, true), (fighter, 3, false)] {
        sqlx::query(
            "INSERT INTO character_classes (character_id, class_id, level, is_primary) VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(class_id)
        .bind(level)
        .bind(is_primary)
        .execute(&app.pool)
        .await
        .unwrap();
    }

    // Saving other values, with and without the current class.
    put(&app, &token, id, json!({ "inspiration": true, "gp": 7 })).await;
    put(
        &app,
        &token,
        id,
        json!({ "class_id": wizard, "notes": "x" }),
    )
    .await;
    let mut expected = vec![(wizard, 5, true), (fighter, 3, false)];
    assert_eq!(classes(&app.pool, id).await, expected);

    // Picking the other class makes it the primary one, at its own level.
    put(&app, &token, id, json!({ "class_id": fighter })).await;
    expected = vec![(wizard, 5, false), (fighter, 3, true)];
    assert_eq!(classes(&app.pool, id).await, expected);

    // A class the character does not have yet still starts at the XP level.
    put(&app, &token, id, json!({ "class_id": rogue })).await;
    expected = vec![(wizard, 5, false), (fighter, 3, false), (rogue, 1, true)];
    assert_eq!(classes(&app.pool, id).await, expected);
}
