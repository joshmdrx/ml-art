// Deserialize-only contract structs trigger dead_code under `-D warnings`.
// See `decisions.md` 2026-05-27 — Pre-commit hooks.
#![allow(dead_code)]

mod common;

use common::{
    app_with_auth_and_fixed_vector, app_with_auth_fixed_vector_and_store, app_with_test_auth,
    get_json_authed, send_authed, store_with_uploads, MIGRATOR,
};
use ml_art_core::object_store::Retention;
use pgvector::Vector;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;

const ALICE: &str = "test-user_test_alice";
const BOB: &str = "test-user_test_bob";
const ARTWORK_BLUE_MORNING: &str = "bbb11111-1111-1111-1111-111111111111";
const ARTWORK_STONE_FORM: &str = "bbb33333-3333-3333-3333-333333333333"; // owned by bruno

// ─────────────────────────────────────────────────────────────────────────────
// Wire shapes for parsing
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Debug)]
struct StudioArtist {
    slug: String,
    display_name: String,
    status: String,
}

#[derive(Deserialize, Debug)]
struct ArtworkSummary {
    id: String,
    title: Option<String>,
    status: String,
    primary_image_url: Option<String>,
}

#[derive(Deserialize, Debug)]
struct Page<T> {
    items: Vec<T>,
}

#[derive(Deserialize, Debug)]
struct ArtworkDetail {
    id: String,
    title: Option<String>,
    status: String,
    description: Option<String>,
    images: Vec<Image>,
}

#[derive(Deserialize, Debug)]
struct Image {
    id: String,
    s3_key: String,
    url: String,
    is_primary: bool,
}

// ─────────────────────────────────────────────────────────────────────────────
// /v1/studio/me
// ─────────────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_me_returns_linked_artist(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let (status, artist): (_, StudioArtist) = get_json_authed(app, "/v1/studio/me", ALICE).await;
    assert_eq!(status, 200);
    assert_eq!(artist.slug, "alice-test");
    assert_eq!(artist.display_name, "Alice Test");
    assert_eq!(artist.status, "active");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_me_unread_inquiry_count_excludes_pending_and_read(pool: PgPool) {
    // T-074 — the badge count must match the deliverable-and-unread
    // semantic exactly:
    //   - delivered + unread  → counted
    //   - delivered + read    → not counted
    //   - pending-verification (delivered_at IS NULL) → not counted
    //     (the artist hasn't been emailed about these yet)
    let app = app_with_test_auth(pool.clone());

    // Alice's seed: no inquiries.
    let (status, me): (_, serde_json::Value) =
        get_json_authed(app.clone(), "/v1/studio/me", ALICE).await;
    assert_eq!(status, 200);
    assert_eq!(me["unread_inquiry_count"], 0, "baseline = 0");

    // Insert three rows: delivered+unread (counts), delivered+read (not),
    // and pending (not).
    sqlx::query(
        r#"
        INSERT INTO inquiries
            (id, artwork_id, artist_id, from_email, from_name, message,
             verified_at, delivered_at, read_at)
        VALUES
            (gen_random_uuid(), $1::uuid, $2::uuid, 'a@example.com', 'A', 'msg',
             now(), now(), NULL),
            (gen_random_uuid(), $1::uuid, $2::uuid, 'b@example.com', 'B', 'msg',
             now(), now(), now()),
            (gen_random_uuid(), $1::uuid, $2::uuid, 'c@example.com', 'C', 'msg',
             NULL, NULL, NULL)
        "#,
    )
    .bind(ARTWORK_BLUE_MORNING)
    .bind("aaa11111-1111-1111-1111-111111111111")
    .execute(&pool)
    .await
    .unwrap();

    let (_, me): (_, serde_json::Value) = get_json_authed(app, "/v1/studio/me", ALICE).await;
    assert_eq!(
        me["unread_inquiry_count"], 1,
        "only the delivered+unread row counts"
    );
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_me_404s_for_non_artist_user(pool: PgPool) {
    // Bob is a signed-in user with no `artists.user_id` link. Studio
    // must return 404, not 401, so we don't leak "yes there are artists
    // but you're not one."
    let app = app_with_test_auth(pool);
    let (status, _) = common::get_status_authed(app, "/v1/studio/me", BOB).await;
    assert_eq!(status, 404);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_me_401s_without_auth(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let (status, _) = common::get_status(app, "/v1/studio/me").await;
    assert_eq!(status, 401);
}

// ─────────────────────────────────────────────────────────────────────────────
// /v1/studio/artworks GET
// ─────────────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_list_returns_only_my_artworks(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let (status, page): (_, Page<ArtworkSummary>) =
        get_json_authed(app, "/v1/studio/artworks", ALICE).await;
    assert_eq!(status, 200);
    // Alice owns Blue Morning + Crimson Field; she does NOT own Bruno's
    // Stone Form pieces or Carmen's Linocut Study or the Hidden Sketch draft.
    let titles: Vec<_> = page.items.iter().filter_map(|a| a.title.clone()).collect();
    assert!(titles.contains(&"Blue Morning".to_string()));
    assert!(titles.contains(&"Crimson Field".to_string()));
    assert!(!titles.contains(&"Stone Form I".to_string()));
    assert!(!titles.contains(&"Linocut Study".to_string()));
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_list_includes_drafts(pool: PgPool) {
    // Add a draft for alice and verify it shows up (the public /artists
    // endpoint hides drafts; studio must surface them).
    let app = app_with_test_auth(pool.clone());
    sqlx::query(
        r#"
        INSERT INTO artworks (id, artist_id, title, status)
        VALUES (gen_random_uuid(), $1, 'Draft Test', 'draft')
        "#,
    )
    .bind(uuid::Uuid::parse_str("aaa11111-1111-1111-1111-111111111111").unwrap())
    .execute(&pool)
    .await
    .unwrap();

    let (_, page): (_, Page<ArtworkSummary>) =
        get_json_authed(app, "/v1/studio/artworks", ALICE).await;
    let draft = page
        .items
        .iter()
        .find(|a| a.title.as_deref() == Some("Draft Test"));
    assert!(draft.is_some(), "draft should be visible to its artist");
    assert_eq!(draft.unwrap().status, "draft");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_status_filter(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let (_, drafts): (_, Page<ArtworkSummary>) =
        get_json_authed(app.clone(), "/v1/studio/artworks?status=draft", ALICE).await;
    let (_, published): (_, Page<ArtworkSummary>) =
        get_json_authed(app, "/v1/studio/artworks?status=published", ALICE).await;
    // Alice's seed has no drafts; both her artworks are published.
    assert_eq!(drafts.items.len(), 0);
    assert!(published.items.iter().all(|a| a.status == "published"));
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_list_401_for_non_artist(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let (status, _) = common::get_status_authed(app, "/v1/studio/artworks", BOB).await;
    assert_eq!(status, 404);
}

// ─────────────────────────────────────────────────────────────────────────────
// /v1/studio/artworks POST (create)
// ─────────────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_create_defaults_to_draft(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let body = json!({
        "title": "Untitled Study",
        "medium": "Watercolour",
        "price_cents": 75000,
        "currency": "GBP",
    })
    .to_string();
    let (status, bytes) = send_authed(app, "POST", "/v1/studio/artworks", ALICE, Some(&body)).await;
    assert_eq!(status, 201);
    let created: ArtworkSummary = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(created.title.as_deref(), Some("Untitled Study"));
    assert_eq!(created.status, "draft");
    assert!(created.primary_image_url.is_none());
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_create_rejects_bad_availability(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let body = json!({
        "title": "Bad",
        "availability": "stolen",
    })
    .to_string();
    let (status, _) = send_authed(app, "POST", "/v1/studio/artworks", ALICE, Some(&body)).await;
    assert_eq!(status, 400);
}

// ── T-070 dimensions validation ────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_create_persists_validated_dimensions(pool: PgPool) {
    let app = app_with_test_auth(pool.clone());
    let body = json!({
        "title": "T-070 Test",
        "dimensions": {"width": 80, "height": 60, "depth": 4},
    })
    .to_string();
    let (status, bytes) = send_authed(app, "POST", "/v1/studio/artworks", ALICE, Some(&body)).await;
    assert_eq!(status, 201, "body: {}", String::from_utf8_lossy(&bytes));
    let created: ArtworkSummary = serde_json::from_slice(&bytes).unwrap();

    let dims: serde_json::Value =
        sqlx::query_scalar("SELECT dimensions FROM artworks WHERE id = $1::uuid")
            .bind(&created.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    // Validator normalises: unit defaulted, fields sorted, depth kept.
    assert_eq!(dims["unit"], "cm");
    assert_eq!(dims["width"], 80);
    assert_eq!(dims["height"], 60);
    assert_eq!(dims["depth"], 4);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_create_rejects_malformed_dimensions(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let body = json!({
        "title": "T-070 Test Bad",
        "dimensions": {"width": 80},   // missing height
    })
    .to_string();
    let (status, bytes) = send_authed(app, "POST", "/v1/studio/artworks", ALICE, Some(&body)).await;
    assert_eq!(status, 400);
    let msg = String::from_utf8_lossy(&bytes);
    assert!(msg.contains("height"), "{msg}");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_create_rejects_oversize_dimensions(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let body = json!({
        "title": "T-070 Test Huge",
        "dimensions": {"width": 50000, "height": 60},
    })
    .to_string();
    let (status, bytes) = send_authed(app, "POST", "/v1/studio/artworks", ALICE, Some(&body)).await;
    assert_eq!(status, 400);
    assert!(String::from_utf8_lossy(&bytes).contains("5000"));
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_patch_dimensions_normalises(pool: PgPool) {
    let app = app_with_test_auth(pool.clone());
    let body = json!({"dimensions": {"width": 90, "height": 70}}).to_string();
    let (status, _) = send_authed(
        app,
        "PATCH",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}"),
        ALICE,
        Some(&body),
    )
    .await;
    assert_eq!(status, 200);
    let dims: serde_json::Value =
        sqlx::query_scalar("SELECT dimensions FROM artworks WHERE id = $1::uuid")
            .bind(ARTWORK_BLUE_MORNING)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(dims["unit"], "cm");
    assert_eq!(dims["width"], 90);
    assert_eq!(dims["height"], 70);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_patch_dimensions_omitted_preserves(pool: PgPool) {
    // Pre-seed dimensions; a PATCH that doesn't mention `dimensions` must not touch the column.
    let app = app_with_test_auth(pool.clone());
    sqlx::query(
        r#"UPDATE artworks
           SET dimensions = jsonb_build_object('unit','cm','width',50,'height',50)
           WHERE id = $1::uuid"#,
    )
    .bind(ARTWORK_BLUE_MORNING)
    .execute(&pool)
    .await
    .unwrap();

    let body = json!({"title": "Re-titled"}).to_string();
    let (status, _) = send_authed(
        app,
        "PATCH",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}"),
        ALICE,
        Some(&body),
    )
    .await;
    assert_eq!(status, 200);
    let dims: serde_json::Value =
        sqlx::query_scalar("SELECT dimensions FROM artworks WHERE id = $1::uuid")
            .bind(ARTWORK_BLUE_MORNING)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(dims["width"], 50);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_patch_dimensions_null_clears(pool: PgPool) {
    // T-072 — explicit JSON `null` in a PATCH body must clear the
    // column. Before the deserialize_double_option fix, serde
    // collapsed null → None at deserialize time so this branch
    // silently never fired and artists couldn't remove dimensions
    // once entered.
    let app = app_with_test_auth(pool.clone());
    sqlx::query(
        r#"UPDATE artworks
           SET dimensions = jsonb_build_object('unit','cm','width',50,'height',50)
           WHERE id = $1::uuid"#,
    )
    .bind(ARTWORK_BLUE_MORNING)
    .execute(&pool)
    .await
    .unwrap();

    let body = json!({"dimensions": serde_json::Value::Null}).to_string();
    let (status, _) = send_authed(
        app,
        "PATCH",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}"),
        ALICE,
        Some(&body),
    )
    .await;
    assert_eq!(status, 200);

    let dims: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT dimensions FROM artworks WHERE id = $1::uuid")
            .bind(ARTWORK_BLUE_MORNING)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        dims.is_none(),
        "dimensions column should be NULL after clear"
    );
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_create_accepts_medium_category(pool: PgPool) {
    // T-073 — canonical category persists on create; free-text
    // `medium` lives alongside it as the materials field.
    let app = app_with_test_auth(pool.clone());
    let body = json!({
        "title": "Test work",
        "medium_category": "painting",
        "medium": "Oil on linen",
    })
    .to_string();
    let (status, bytes) = send_authed(app, "POST", "/v1/studio/artworks", ALICE, Some(&body)).await;
    assert_eq!(status, 201);
    let created: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(created["medium_category"], "painting");
    assert_eq!(created["medium"], "Oil on linen");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_create_rejects_unknown_medium_category(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let body = json!({"title": "Bad", "medium_category": "Painting"}).to_string(); // wrong case
    let (status, _) = send_authed(app, "POST", "/v1/studio/artworks", ALICE, Some(&body)).await;
    assert_eq!(status, 400);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_patch_medium_category_sets_then_clears(pool: PgPool) {
    // T-073 — three-state patch semantic on medium_category: set,
    // leave-alone, clear-via-null. Mirrors the dimensions test.
    let app = app_with_test_auth(pool.clone());

    // 1. Set
    let body = json!({"medium_category": "print"}).to_string();
    let (status, _) = send_authed(
        app.clone(),
        "PATCH",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}"),
        ALICE,
        Some(&body),
    )
    .await;
    assert_eq!(status, 200);
    let v: Option<String> =
        sqlx::query_scalar("SELECT medium_category FROM artworks WHERE id=$1::uuid")
            .bind(ARTWORK_BLUE_MORNING)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(v.as_deref(), Some("print"));

    // 2. Omit → unchanged
    let body = json!({"title": "Reset Title"}).to_string();
    send_authed(
        app.clone(),
        "PATCH",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}"),
        ALICE,
        Some(&body),
    )
    .await;
    let v: Option<String> =
        sqlx::query_scalar("SELECT medium_category FROM artworks WHERE id=$1::uuid")
            .bind(ARTWORK_BLUE_MORNING)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(v.as_deref(), Some("print"), "omit must leave alone");

    // 3. Clear via null
    let body = json!({"medium_category": serde_json::Value::Null}).to_string();
    send_authed(
        app,
        "PATCH",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}"),
        ALICE,
        Some(&body),
    )
    .await;
    let v: Option<String> =
        sqlx::query_scalar("SELECT medium_category FROM artworks WHERE id=$1::uuid")
            .bind(ARTWORK_BLUE_MORNING)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(v.is_none(), "explicit null clears");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_patch_description_null_clears(pool: PgPool) {
    // T-072 — same clear-via-null path for a text column. Picked
    // description because it's the most-likely-cleared field after
    // dimensions; covers the String branch of the deserializer.
    let app = app_with_test_auth(pool.clone());
    sqlx::query("UPDATE artworks SET description = 'something' WHERE id = $1::uuid")
        .bind(ARTWORK_BLUE_MORNING)
        .execute(&pool)
        .await
        .unwrap();

    let body = json!({"description": serde_json::Value::Null}).to_string();
    let (status, _) = send_authed(
        app,
        "PATCH",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}"),
        ALICE,
        Some(&body),
    )
    .await;
    assert_eq!(status, 200);

    let desc: Option<String> =
        sqlx::query_scalar("SELECT description FROM artworks WHERE id = $1::uuid")
            .bind(ARTWORK_BLUE_MORNING)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(desc.is_none(), "description should be NULL after clear");
}

// ── /v1/studio/artworks misc ───────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_create_404s_for_non_artist(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let body = json!({"title": "Bob's first work"}).to_string();
    let (status, _) = send_authed(app, "POST", "/v1/studio/artworks", BOB, Some(&body)).await;
    assert_eq!(status, 404);
}

// ─────────────────────────────────────────────────────────────────────────────
// /v1/studio/artworks/:id PATCH
// ─────────────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_patch_updates_title_and_medium(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let body = json!({"title": "Blue Morning (rev)", "medium": "Oil on linen"}).to_string();
    let (status, bytes) = send_authed(
        app,
        "PATCH",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}"),
        ALICE,
        Some(&body),
    )
    .await;
    assert_eq!(status, 200);
    let updated: ArtworkSummary = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(updated.title.as_deref(), Some("Blue Morning (rev)"));
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_patch_status_to_published_stamps_published_at(pool: PgPool) {
    // Create a draft, flip it to published, observe published_at populates.
    let app = app_with_test_auth(pool.clone());
    let create_body = json!({"title": "Draft → Published"}).to_string();
    let (_, bytes) = send_authed(
        app.clone(),
        "POST",
        "/v1/studio/artworks",
        ALICE,
        Some(&create_body),
    )
    .await;
    let created: ArtworkSummary = serde_json::from_slice(&bytes).unwrap();

    let patch_body = json!({"status": "published"}).to_string();
    let (status, _) = send_authed(
        app,
        "PATCH",
        &format!("/v1/studio/artworks/{}", created.id),
        ALICE,
        Some(&patch_body),
    )
    .await;
    assert_eq!(status, 200);

    // Direct DB check that published_at is stamped.
    let (published_at,): (Option<chrono::DateTime<chrono::Utc>>,) =
        sqlx::query_as("SELECT published_at FROM artworks WHERE id = $1")
            .bind(uuid::Uuid::parse_str(&created.id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        published_at.is_some(),
        "published_at should populate on status='published'"
    );
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_patch_rejects_bad_status(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let body = json!({"status": "private"}).to_string();
    let (status, _) = send_authed(
        app,
        "PATCH",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}"),
        ALICE,
        Some(&body),
    )
    .await;
    assert_eq!(status, 400);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_alice_cannot_patch_brunos_artwork(pool: PgPool) {
    // Cross-artist access must 404 — both "doesn't exist" and "exists
    // but you can't touch it" collapse to the same response so we
    // don't leak Bruno's catalog to Alice.
    let app = app_with_test_auth(pool);
    let body = json!({"title": "Pwn'd"}).to_string();
    let (status, _) = send_authed(
        app,
        "PATCH",
        &format!("/v1/studio/artworks/{ARTWORK_STONE_FORM}"),
        ALICE,
        Some(&body),
    )
    .await;
    assert_eq!(status, 404);
}

// ─────────────────────────────────────────────────────────────────────────────
// /v1/studio/artworks/:id DELETE
// ─────────────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_delete_soft_deletes(pool: PgPool) {
    let app = app_with_test_auth(pool.clone());
    let (status, _) = send_authed(
        app.clone(),
        "DELETE",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}"),
        ALICE,
        None,
    )
    .await;
    assert_eq!(status, 204);

    // Second delete → 404 (the row is now soft-deleted; the filter
    // `deleted_at IS NULL` excludes it).
    let (status, _) = send_authed(
        app,
        "DELETE",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}"),
        ALICE,
        None,
    )
    .await;
    assert_eq!(status, 404);

    // Public detail endpoint must also 404 — soft-deleted means hidden.
    let (deleted_at,): (Option<chrono::DateTime<chrono::Utc>>,) =
        sqlx::query_as("SELECT deleted_at FROM artworks WHERE id = $1")
            .bind(uuid::Uuid::parse_str(ARTWORK_BLUE_MORNING).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(deleted_at.is_some());
}

// ─────────────────────────────────────────────────────────────────────────────
// /v1/studio/artworks/:id/images
// ─────────────────────────────────────────────────────────────────────────────

fn unit_vector_at(pos: usize) -> Vector {
    let mut v = vec![0.0_f32; 1024];
    v[pos] = 1.0;
    Vector::from(v)
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_add_image_first_is_primary_and_embeds(pool: PgPool) {
    // Use the fixed-vector app so the inline `process_image` call
    // succeeds without hitting Jina. Create a fresh artwork (no
    // existing primary), then add its first image. Asserts: the row
    // lands, is_primary=true by default, and an embedding row appears.
    let store = store_with_uploads(&["uploads/test-embed.jpg"]).await;
    let app = app_with_auth_fixed_vector_and_store(pool.clone(), unit_vector_at(321), store);

    let created: ArtworkSummary = {
        let body = json!({"title": "Embed Me"}).to_string();
        let (_, bytes) = send_authed(
            app.clone(),
            "POST",
            "/v1/studio/artworks",
            ALICE,
            Some(&body),
        )
        .await;
        serde_json::from_slice(&bytes).unwrap()
    };

    let add_body = json!({"s3_key": "uploads/test-embed.jpg"}).to_string();
    let (status, bytes) = send_authed(
        app,
        "POST",
        &format!("/v1/studio/artworks/{}/images", created.id),
        ALICE,
        Some(&add_body),
    )
    .await;
    assert_eq!(status, 201);
    let img: Image = serde_json::from_slice(&bytes).unwrap();
    assert!(img.is_primary, "first image defaults to primary");
    assert!(img.url.ends_with("/uploads/test-embed.jpg"));

    // Embedding row landed via T-036's process_image.
    let (n,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM artwork_embeddings WHERE artwork_id = $1")
            .bind(uuid::Uuid::parse_str(&created.id).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(n, 1, "primary image add should create one embedding row");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_add_image_copies_dims_from_uploads_row(pool: PgPool) {
    // Pre-seed an `uploads` row with known width/height (as if it came
    // from /v1/uploads/image, which would have probed the bytes via
    // imagesize::blob_size). Then add an artwork_image referencing
    // that s3_key and assert the dims carry over.
    let upload_key = "uploads/dim-copy-test.png";
    let store = store_with_uploads(&[upload_key]).await;
    let app = app_with_auth_fixed_vector_and_store(pool.clone(), unit_vector_at(99), store);

    sqlx::query(
        r#"
        INSERT INTO uploads (id, s3_key, user_id, width, height)
        VALUES (gen_random_uuid(), $1,
                '88888888-8888-8888-8888-888888888888'::uuid,
                640, 480)
        "#,
    )
    .bind(upload_key)
    .execute(&pool)
    .await
    .unwrap();

    let created: ArtworkSummary = {
        let body = json!({"title": "Dim Test"}).to_string();
        let (_, bytes) = send_authed(
            app.clone(),
            "POST",
            "/v1/studio/artworks",
            ALICE,
            Some(&body),
        )
        .await;
        serde_json::from_slice(&bytes).unwrap()
    };

    // Client omits width/height entirely — the handler should still
    // pick them up from the uploads row.
    let add_body = json!({"s3_key": upload_key}).to_string();
    let (status, _bytes) = send_authed(
        app,
        "POST",
        &format!("/v1/studio/artworks/{}/images", created.id),
        ALICE,
        Some(&add_body),
    )
    .await;
    assert_eq!(status, 201);

    let (w, h): (Option<i32>, Option<i32>) = sqlx::query_as(
        "SELECT width, height FROM artwork_images
         WHERE artwork_id = $1::uuid AND s3_key = $2",
    )
    .bind(&created.id)
    .bind(upload_key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(w, Some(640), "width copied from uploads row");
    assert_eq!(h, Some(480), "height copied from uploads row");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_add_image_falls_back_to_body_for_non_upload_keys(pool: PgPool) {
    // s3_key NOT under `uploads/` (e.g. seed-bucket key) → no uploads
    // row to copy from; honour whatever the body sent.
    let app = app_with_auth_and_fixed_vector(pool.clone(), unit_vector_at(100));

    let created: ArtworkSummary = {
        let body = json!({"title": "Demo Path"}).to_string();
        let (_, bytes) = send_authed(
            app.clone(),
            "POST",
            "/v1/studio/artworks",
            ALICE,
            Some(&body),
        )
        .await;
        serde_json::from_slice(&bytes).unwrap()
    };

    let add_body = json!({
        "s3_key": "demo/some-other/key.jpg",
        "width": 1200,
        "height": 800,
    })
    .to_string();
    let (status, _) = send_authed(
        app,
        "POST",
        &format!("/v1/studio/artworks/{}/images", created.id),
        ALICE,
        Some(&add_body),
    )
    .await;
    assert_eq!(status, 201);

    let (w, h): (Option<i32>, Option<i32>) =
        sqlx::query_as("SELECT width, height FROM artwork_images WHERE artwork_id = $1::uuid")
            .bind(&created.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(w, Some(1200));
    assert_eq!(h, Some(800));
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_add_image_rejects_second_primary(pool: PgPool) {
    // Blue Morning already has a primary image (from the seed).
    // Adding another with is_primary=true must fail before INSERT.
    let app = app_with_auth_and_fixed_vector(pool, unit_vector_at(1));
    let body = json!({"s3_key": "uploads/another.jpg", "is_primary": true}).to_string();
    let (status, _) = send_authed(
        app,
        "POST",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}/images"),
        ALICE,
        Some(&body),
    )
    .await;
    assert_eq!(status, 400);
}

// ─── T-089: retention tags on attach / remove ───────────────────────────────

/// Create a fresh draft artwork as Alice and return its id.
async fn create_artwork(app: axum::Router, title: &str) -> String {
    let body = json!({ "title": title }).to_string();
    let (status, bytes) = send_authed(app, "POST", "/v1/studio/artworks", ALICE, Some(&body)).await;
    assert_eq!(status, 201);
    serde_json::from_slice::<ArtworkSummary>(&bytes).unwrap().id
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_add_image_marks_upload_attached(pool: PgPool) {
    // The lifecycle rule deletes `state=pending` objects after 90 days.
    // Attaching an upload to an artwork must flip it to `attached`, or
    // the artist's image silently disappears three months later.
    let key = "uploads/keep-me.jpg";
    let store = store_with_uploads(&[key]).await;
    assert_eq!(store.test_retention(key), Some(Retention::Pending));
    let app = app_with_auth_fixed_vector_and_store(pool, unit_vector_at(201), store.clone());

    let art = create_artwork(app.clone(), "Keep Me").await;
    let (status, _) = send_authed(
        app,
        "POST",
        &format!("/v1/studio/artworks/{art}/images"),
        ALICE,
        Some(&json!({ "s3_key": key }).to_string()),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(store.test_retention(key), Some(Retention::Attached));
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_add_image_400s_for_unknown_upload_key(pool: PgPool) {
    // A key that isn't in the bucket can't be protected, so refuse it
    // before any row is written.
    let store = store_with_uploads(&[]).await;
    let app = app_with_auth_fixed_vector_and_store(pool.clone(), unit_vector_at(202), store);

    let art = create_artwork(app.clone(), "Ghost").await;
    let (status, _) = send_authed(
        app,
        "POST",
        &format!("/v1/studio/artworks/{art}/images"),
        ALICE,
        Some(&json!({ "s3_key": "uploads/never-uploaded.jpg" }).to_string()),
    )
    .await;
    assert_eq!(status, 400);

    let (n,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM artwork_images WHERE artwork_id = $1::uuid")
            .bind(&art)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(n, 0, "no row for an image we couldn't mark attached");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_remove_last_reference_marks_upload_pending(pool: PgPool) {
    // Same upload attached to two artworks. Removing one keeps it
    // attached; removing the last hands it back to the lifecycle rule.
    let key = "uploads/shared.jpg";
    let store = store_with_uploads(&[key]).await;
    let app =
        app_with_auth_fixed_vector_and_store(pool.clone(), unit_vector_at(203), store.clone());

    let mut image_ids = Vec::new();
    let mut art_ids = Vec::new();
    for title in ["Shared A", "Shared B"] {
        let art = create_artwork(app.clone(), title).await;
        let (status, bytes) = send_authed(
            app.clone(),
            "POST",
            &format!("/v1/studio/artworks/{art}/images"),
            ALICE,
            Some(&json!({ "s3_key": key }).to_string()),
        )
        .await;
        assert_eq!(status, 201);
        image_ids.push(serde_json::from_slice::<Image>(&bytes).unwrap().id);
        art_ids.push(art);
    }
    assert_eq!(store.test_retention(key), Some(Retention::Attached));

    let (status, _) = send_authed(
        app.clone(),
        "DELETE",
        &format!("/v1/studio/artworks/{}/images/{}", art_ids[0], image_ids[0]),
        ALICE,
        None,
    )
    .await;
    assert_eq!(status, 204);
    assert_eq!(
        store.test_retention(key),
        Some(Retention::Attached),
        "still referenced by the second artwork"
    );

    let (status, _) = send_authed(
        app,
        "DELETE",
        &format!("/v1/studio/artworks/{}/images/{}", art_ids[1], image_ids[1]),
        ALICE,
        None,
    )
    .await;
    assert_eq!(status, 204);
    assert_eq!(store.test_retention(key), Some(Retention::Pending));
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_remove_image(pool: PgPool) {
    let app = app_with_test_auth(pool.clone());

    // Find the primary image id for Blue Morning.
    let (image_id,): (uuid::Uuid,) =
        sqlx::query_as("SELECT id FROM artwork_images WHERE artwork_id = $1 AND is_primary")
            .bind(uuid::Uuid::parse_str(ARTWORK_BLUE_MORNING).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();

    let (status, _) = send_authed(
        app,
        "DELETE",
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}/images/{image_id}"),
        ALICE,
        None,
    )
    .await;
    assert_eq!(status, 204);

    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM artwork_images WHERE id = $1")
        .bind(image_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_remove_image_404s_for_cross_artist(pool: PgPool) {
    // Pick an image belonging to Bruno's artwork. Alice attempts delete
    // → 404 (ownership boundary).
    let app = app_with_test_auth(pool.clone());
    let (image_id, art_id): (uuid::Uuid, uuid::Uuid) = sqlx::query_as(
        r#"SELECT ai.id, ai.artwork_id
           FROM artwork_images ai
           JOIN artworks a ON a.id = ai.artwork_id
           WHERE a.artist_id = $1
           LIMIT 1"#,
    )
    .bind(uuid::Uuid::parse_str("aaa22222-2222-2222-2222-222222222222").unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();

    let (status, _) = send_authed(
        app,
        "DELETE",
        &format!("/v1/studio/artworks/{art_id}/images/{image_id}"),
        ALICE,
        None,
    )
    .await;
    assert_eq!(status, 404);
}

// ─────────────────────────────────────────────────────────────────────────────
// Detail endpoint
// ─────────────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_detail_returns_images(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let (status, detail): (_, ArtworkDetail) = get_json_authed(
        app,
        &format!("/v1/studio/artworks/{ARTWORK_BLUE_MORNING}"),
        ALICE,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(detail.status, "published");
    assert_eq!(detail.title.as_deref(), Some("Blue Morning"));
    assert_eq!(detail.images.len(), 1);
    assert!(detail.images[0].is_primary);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_artworks_detail_404s_for_cross_artist(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let (status, _) = common::get_status_authed(
        app,
        &format!("/v1/studio/artworks/{ARTWORK_STONE_FORM}"),
        ALICE,
    )
    .await;
    assert_eq!(status, 404);
}

// ─────────────────────────────────────────────────────────────────────────────
// PATCH /v1/studio/settings
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Debug)]
struct ArtistSettings {
    bio: Option<String>,
    artist_statement: Option<String>,
    location: Option<String>,
    city: Option<String>,
    website_url: Option<String>,
    status: String,
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_settings_patch_updates_bio_and_statement(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let body = json!({
        "bio": "Painter exploring weather in oils.",
        "artist_statement": "Light is the only subject.",
    })
    .to_string();
    let (status, bytes) =
        send_authed(app, "PATCH", "/v1/studio/settings", ALICE, Some(&body)).await;
    assert_eq!(status, 200);
    let updated: ArtistSettings = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        updated.bio.as_deref(),
        Some("Painter exploring weather in oils.")
    );
    assert_eq!(
        updated.artist_statement.as_deref(),
        Some("Light is the only subject.")
    );
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_settings_patch_changing_location_clears_geocoded(pool: PgPool) {
    // The seed pre-populates alice's city/country/lat/lng. Editing
    // location must clear those so the async geocode job re-runs.
    let app = app_with_test_auth(pool.clone());
    let body = json!({"location": "Paris, FR"}).to_string();
    let (status, _) = send_authed(app, "PATCH", "/v1/studio/settings", ALICE, Some(&body)).await;
    assert_eq!(status, 200);

    let (city, country, lat): (Option<String>, Option<String>, Option<f64>) =
        sqlx::query_as("SELECT city, country, lat FROM artists WHERE slug = 'alice-test'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(city.is_none(), "city should be cleared on location change");
    assert!(country.is_none(), "country should be cleared");
    assert!(lat.is_none(), "lat should be cleared");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_settings_patch_rejects_bad_status(pool: PgPool) {
    // Self-serve only accepts 'active' / 'paused'. Anything else 400s
    // — including 'pending' / 'rejected' (admin-controlled).
    let app = app_with_test_auth(pool);
    for bad in ["pending", "rejected", "deleted", ""] {
        let body = json!({"status": bad}).to_string();
        let (status, _) = send_authed(
            app.clone(),
            "PATCH",
            "/v1/studio/settings",
            ALICE,
            Some(&body),
        )
        .await;
        assert_eq!(status, 400, "status `{bad}` should be rejected");
    }
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_settings_patch_rejects_non_http_url(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let body = json!({"website_url": "ftp://example.com"}).to_string();
    let (status, _) = send_authed(app, "PATCH", "/v1/studio/settings", ALICE, Some(&body)).await;
    assert_eq!(status, 400);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn studio_settings_patch_404s_for_non_artist(pool: PgPool) {
    let app = app_with_test_auth(pool);
    let body = json!({"bio": "I have no artist row"}).to_string();
    let (status, _) = send_authed(app, "PATCH", "/v1/studio/settings", BOB, Some(&body)).await;
    assert_eq!(status, 404);
}

// ─────────────────────────────────────────────────────────────────────────────
// Public surface: status = 'paused' hides the artist from search
// ─────────────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn paused_artist_disappears_from_search(pool: PgPool) {
    // Flip alice to 'paused' via the studio settings endpoint; confirm
    // her artworks no longer surface in keyword search results.
    let app = app_with_test_auth(pool.clone());
    let body = json!({"status": "paused"}).to_string();
    let (status, _) = send_authed(
        app.clone(),
        "PATCH",
        "/v1/studio/settings",
        ALICE,
        Some(&body),
    )
    .await;
    assert_eq!(status, 200);

    // Alice's artworks include 'Blue Morning' — search for that
    // title; it must not appear.
    #[derive(Deserialize)]
    struct Page {
        items: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        title: Option<String>,
    }
    let (_, page): (_, Page) = common::get_json(app, "/v1/search?q=Blue+Morning").await;
    let blue_morning = page
        .items
        .iter()
        .any(|i| i.title.as_deref() == Some("Blue Morning"));
    assert!(
        !blue_morning,
        "Blue Morning should not appear in search results once alice is paused"
    );
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn paused_artist_artwork_detail_404s(pool: PgPool) {
    // Same check at the artwork detail endpoint: paused artist's
    // artwork must 404, not render.
    let app = app_with_test_auth(pool);
    let body = json!({"status": "paused"}).to_string();
    let (status, _) = send_authed(
        app.clone(),
        "PATCH",
        "/v1/studio/settings",
        ALICE,
        Some(&body),
    )
    .await;
    assert_eq!(status, 200);

    let (status, _) =
        common::get_status(app, &format!("/v1/artworks/{ARTWORK_BLUE_MORNING}")).await;
    assert_eq!(status, 404);
}

#[derive(Deserialize)]
struct MeTerms {
    status: String,
    terms_accepted: bool,
}

/// T-096 — a page that was never published can't be "unpublished", and
/// publishing it from settings needs the current terms on file.
#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn unpublished_pages_publish_only_with_the_terms(pool: PgPool) {
    sqlx::query("UPDATE artists SET status = 'pending' WHERE slug = 'alice-test'")
        .execute(&pool)
        .await
        .unwrap();
    let app = app_with_test_auth(pool.clone());

    let (_, me): (_, MeTerms) = get_json_authed(app.clone(), "/v1/studio/me", ALICE).await;
    assert_eq!(me.status, "pending");
    assert!(!me.terms_accepted);

    let patch = |status: &'static str| {
        let app = app.clone();
        async move {
            send_authed(
                app,
                "PATCH",
                "/v1/studio/settings",
                ALICE,
                Some(&format!(r#"{{"status":"{status}"}}"#)),
            )
            .await
            .0
        }
    };
    assert_eq!(patch("paused").await, 400);
    assert_eq!(patch("active").await, 400, "no terms on file yet");

    ml_art_core::policies::record(
        &pool,
        uuid::Uuid::parse_str("88888888-8888-8888-8888-888888888888").unwrap(),
        ml_art_core::policies::Policy::Terms,
        ml_art_core::policies::TERMS_VERSION,
        None,
    )
    .await
    .unwrap();
    let (_, me): (_, MeTerms) = get_json_authed(app.clone(), "/v1/studio/me", ALICE).await;
    assert!(me.terms_accepted);
    assert_eq!(patch("active").await, 200);
    // Once published, the usual toggle works both ways.
    assert_eq!(patch("paused").await, 200);
    assert_eq!(patch("active").await, 200);
}
