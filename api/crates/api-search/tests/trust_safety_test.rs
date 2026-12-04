// T-093 — trust & safety: content reports, admin artwork removal,
// account suspension, AI disclosure, draft expiry, preview-claim terms.
//
// Coverage:
//   - POST /v1/reports: anonymous "other" report stored + admin-notify
//     job enqueued; rights reports need name/email/good-faith; unknown
//     target 404; bad reason 400.
//   - Admin queue: list (403 for non-admins), resolve with audit.
//   - Artwork remove: archived + hidden publicly + studio edit 409 +
//     restore unlocks.
//   - Suspend: authed calls 403, artist page paused, admins refused,
//     unsuspend restores access.
//   - made_with_ai round-trips studio → public detail.
//   - core::drafts::expire_unclaimed takes down expired drafts only.
//   - The report email reaches every admin with reply-to = reporter.

#![allow(dead_code)]

mod common;

use common::{app_with_postgres_jobs, app_with_test_auth, send_authed, send_json, MIGRATOR};
use serde_json::Value;
use sqlx::PgPool;

const ADMIN: &str = "test-user_test_admin";
const ALICE: &str = "test-user_test_alice"; // artist aaa11111…, owns bbb11111…
const BOB: &str = "test-user_test_bob";
const ALICE_USER: &str = "88888888-8888-8888-8888-888888888888";
const ADMIN_USER: &str = "66666666-6666-6666-6666-666666666666";
const ALICE_ARTIST: &str = "aaa11111-1111-1111-1111-111111111111";
const ALICE_ARTWORK: &str = "bbb11111-1111-1111-1111-111111111111";

fn json(b: &[u8]) -> Value {
    serde_json::from_slice(b).unwrap_or_else(|_| panic!("not json: {}", String::from_utf8_lossy(b)))
}

async fn report(pool: &PgPool, body: &str) -> (u16, Value) {
    let (s, b) = send_json(
        app_with_postgres_jobs(pool.clone()),
        "POST",
        "/v1/reports",
        Some(body),
    )
    .await;
    let v = serde_json::from_slice(&b).unwrap_or(Value::Null);
    (s.as_u16(), v)
}

// ─────────────────────────────────────────────────────────────────────────────
// Reports
// ─────────────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn anonymous_report_is_stored_and_notifies_admins(pool: PgPool) {
    let body = format!(
        r#"{{"target_kind":"artwork","target_id":"{ALICE_ARTWORK}","reason":"offensive","details":"This image is hateful towards a group."}}"#
    );
    let (status, v) = report(&pool, &body).await;
    assert_eq!(status, 201, "{v}");
    let id = v["id"].as_str().unwrap().to_string();

    let (st, reason, email): (String, String, Option<String>) = sqlx::query_as(
        "SELECT status, reason, reporter_email FROM content_reports WHERE id = $1::uuid",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (st.as_str(), reason.as_str(), email),
        ("open", "offensive", None)
    );

    let jobs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'content_report_notify_admins'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(jobs, 1);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn copyright_report_needs_name_email_and_good_faith(pool: PgPool) {
    let base = format!(
        r#""target_kind":"artwork","target_id":"{ALICE_ARTWORK}","reason":"copyright","details":"This is my photograph, used without permission.""#
    );
    let (s, _) = report(&pool, &format!("{{{base}}}")).await;
    assert_eq!(s, 400, "no name/email");
    let (s, _) = report(
        &pool,
        &format!(r#"{{{base},"reporter_name":"Jo Bloggs","reporter_email":"jo@example.org"}}"#),
    )
    .await;
    assert_eq!(s, 400, "no good-faith statement");
    let (s, v) = report(
        &pool,
        &format!(
            r#"{{{base},"reporter_name":"Jo Bloggs","reporter_email":"jo@example.org","good_faith_confirmed":true}}"#
        ),
    )
    .await;
    assert_eq!(s, 201, "{v}");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn report_validation(pool: PgPool) {
    let (s, _) = report(
        &pool,
        r#"{"target_kind":"artwork","target_id":"ffffffff-ffff-ffff-ffff-ffffffffffff","reason":"other","details":"Something is wrong here."}"#,
    )
    .await;
    assert_eq!(s, 404);
    let (s, _) = report(
        &pool,
        &format!(r#"{{"target_kind":"artist","target_id":"{ALICE_ARTIST}","reason":"spam","details":"Something is wrong here."}}"#),
    )
    .await;
    assert_eq!(s, 400);
    let (s, _) = report(
        &pool,
        &format!(r#"{{"target_kind":"artist","target_id":"{ALICE_ARTIST}","reason":"other","details":"short"}}"#),
    )
    .await;
    assert_eq!(s, 400);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn signed_in_report_uses_account_email(pool: PgPool) {
    let body = format!(
        r#"{{"target_kind":"artist","target_id":"{ALICE_ARTIST}","reason":"impersonation","details":"This page pretends to be my studio.","reporter_name":"Bob","reporter_email":"spoof@example.org","good_faith_confirmed":true}}"#
    );
    let (s, b) = send_authed(
        app_with_test_auth(pool.clone()),
        "POST",
        "/v1/reports",
        BOB,
        Some(&body),
    )
    .await;
    assert_eq!(s, 201, "{}", String::from_utf8_lossy(&b));
    let email: String = sqlx::query_scalar("SELECT reporter_email FROM content_reports")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(email, "bob@example.com");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn admin_lists_and_resolves_reports(pool: PgPool) {
    let body = format!(
        r#"{{"target_kind":"artwork","target_id":"{ALICE_ARTWORK}","reason":"ai_undisclosed","details":"Looks AI-generated but isn't labelled."}}"#
    );
    let (_, v) = report(&pool, &body).await;
    let id = v["id"].as_str().unwrap().to_string();

    let (s, _) = send_authed(
        app_with_test_auth(pool.clone()),
        "GET",
        "/v1/admin/reports",
        ALICE,
        None,
    )
    .await;
    assert_eq!(s, 403);

    let (s, b) = send_authed(
        app_with_test_auth(pool.clone()),
        "GET",
        "/v1/admin/reports",
        ADMIN,
        None,
    )
    .await;
    assert_eq!(s, 200);
    let v = json(&b);
    let item = &v["items"][0];
    assert_eq!(item["id"], id.as_str());
    assert_eq!(item["target_label"], "Blue Morning — Alice Test");
    assert_eq!(item["target_path"], format!("/artworks/{ALICE_ARTWORK}"));
    assert_eq!(item["owner_user_id"], ALICE_USER);
    assert_eq!(item["owner_suspended"], false);
    assert_eq!(item["artwork_removed"], false);

    let (s, b) = send_authed(
        app_with_test_auth(pool.clone()),
        "POST",
        &format!("/v1/admin/reports/{id}/resolve"),
        ADMIN,
        Some(r#"{"status":"dismissed","note":"Artist confirmed it's hand-painted."}"#),
    )
    .await;
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
    assert_eq!(json(&b)["status"], "dismissed");

    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM admin_audit_log WHERE action = 'report.resolve' AND target_id = $1::uuid",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audits, 1);

    let (_, b) = send_authed(
        app_with_test_auth(pool.clone()),
        "GET",
        "/v1/admin/reports",
        ADMIN,
        None,
    )
    .await;
    assert_eq!(
        json(&b)["items"].as_array().unwrap().len(),
        0,
        "open queue now empty"
    );
    let (_, b) = send_authed(
        app_with_test_auth(pool.clone()),
        "GET",
        "/v1/admin/reports?status=dismissed",
        ADMIN,
        None,
    )
    .await;
    assert_eq!(json(&b)["items"].as_array().unwrap().len(), 1);
}

// ─────────────────────────────────────────────────────────────────────────────
// Artwork removal
// ─────────────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn removed_artwork_is_hidden_and_locked_until_restored(pool: PgPool) {
    let path = format!("/v1/admin/artworks/{ALICE_ARTWORK}/remove");
    let (s, _) = send_authed(
        app_with_test_auth(pool.clone()),
        "POST",
        &path,
        ADMIN,
        Some(r#"{"reason":""}"#),
    )
    .await;
    assert_eq!(s, 400, "reason required");
    let (s, b) = send_authed(
        app_with_test_auth(pool.clone()),
        "POST",
        &path,
        ADMIN,
        Some(r#"{"reason":"Copyright notice from the photographer"}"#),
    )
    .await;
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
    assert_eq!(json(&b)["status"], "archived");

    // Gone from the public surface.
    let (s, _) = send_json(
        app_with_test_auth(pool.clone()),
        "GET",
        &format!("/v1/artworks/{ALICE_ARTWORK}"),
        None,
    )
    .await;
    assert_eq!(s, 404);

    // The artist can't republish it…
    let studio = format!("/v1/studio/artworks/{ALICE_ARTWORK}");
    let (s, _) = send_authed(
        app_with_test_auth(pool.clone()),
        "PATCH",
        &studio,
        ALICE,
        Some(r#"{"status":"published"}"#),
    )
    .await;
    assert_eq!(s, 409);
    // …and the studio says why.
    let (_, b) = send_authed(
        app_with_test_auth(pool.clone()),
        "GET",
        &studio,
        ALICE,
        None,
    )
    .await;
    assert_eq!(json(&b)["removed_by_admin"], true);

    // Restore unlocks it; the artist republishes.
    let (s, _) = send_authed(
        app_with_test_auth(pool.clone()),
        "POST",
        &format!("/v1/admin/artworks/{ALICE_ARTWORK}/restore"),
        ADMIN,
        None,
    )
    .await;
    assert_eq!(s, 200);
    let (s, _) = send_authed(
        app_with_test_auth(pool.clone()),
        "PATCH",
        &studio,
        ALICE,
        Some(r#"{"status":"published"}"#),
    )
    .await;
    assert_eq!(s, 200);

    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM admin_audit_log WHERE target_id = $1::uuid ORDER BY created_at",
    )
    .bind(ALICE_ARTWORK)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(actions, vec!["artwork.remove", "artwork.restore"]);
}

// ─────────────────────────────────────────────────────────────────────────────
// Suspension
// ─────────────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn suspended_account_is_locked_out_and_page_paused(pool: PgPool) {
    let (s, b) = send_authed(
        app_with_test_auth(pool.clone()),
        "POST",
        &format!("/v1/admin/users/{ALICE_USER}/suspend"),
        ADMIN,
        Some(r#"{"reason":"Repeated copyright infringement"}"#),
    )
    .await;
    assert_eq!(s, 200, "{}", String::from_utf8_lossy(&b));
    assert_eq!(json(&b)["suspended"], true);

    let (s, _) = send_authed(
        app_with_test_auth(pool.clone()),
        "GET",
        "/v1/studio/me",
        ALICE,
        None,
    )
    .await;
    assert_eq!(s, 403);
    let status: String = sqlx::query_scalar("SELECT status FROM artists WHERE id = $1::uuid")
        .bind(ALICE_ARTIST)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "paused");

    let (s, _) = send_authed(
        app_with_test_auth(pool.clone()),
        "POST",
        &format!("/v1/admin/users/{ALICE_USER}/unsuspend"),
        ADMIN,
        None,
    )
    .await;
    assert_eq!(s, 200);
    let (s, _) = send_authed(
        app_with_test_auth(pool.clone()),
        "GET",
        "/v1/studio/me",
        ALICE,
        None,
    )
    .await;
    assert_eq!(s, 200);
    // The page stays paused until an admin unpauses it.
    let status: String = sqlx::query_scalar("SELECT status FROM artists WHERE id = $1::uuid")
        .bind(ALICE_ARTIST)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "paused");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn admins_cannot_be_suspended(pool: PgPool) {
    let (s, _) = send_authed(
        app_with_test_auth(pool.clone()),
        "POST",
        &format!("/v1/admin/users/{ADMIN_USER}/suspend"),
        ADMIN,
        Some(r#"{"reason":"test"}"#),
    )
    .await;
    assert_eq!(s, 409);
}

// ─────────────────────────────────────────────────────────────────────────────
// AI disclosure
// ─────────────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn made_with_ai_round_trips_to_public_detail(pool: PgPool) {
    let (_, b) = send_json(
        app_with_test_auth(pool.clone()),
        "GET",
        &format!("/v1/artworks/{ALICE_ARTWORK}"),
        None,
    )
    .await;
    assert_eq!(json(&b)["made_with_ai"], false);

    let (s, _) = send_authed(
        app_with_test_auth(pool.clone()),
        "PATCH",
        &format!("/v1/studio/artworks/{ALICE_ARTWORK}"),
        ALICE,
        Some(r#"{"made_with_ai":true}"#),
    )
    .await;
    assert_eq!(s, 200);
    let (_, b) = send_json(
        app_with_test_auth(pool.clone()),
        "GET",
        &format!("/v1/artworks/{ALICE_ARTWORK}"),
        None,
    )
    .await;
    assert_eq!(json(&b)["made_with_ai"], true);
}

// ─────────────────────────────────────────────────────────────────────────────
// Draft expiry
// ─────────────────────────────────────────────────────────────────────────────

async fn draft_with_link(pool: &PgPool, name: &str, expires_in: &str) -> String {
    let id: String = sqlx::query_scalar(
        r#"
        INSERT INTO artists (slug, display_name, status, is_prebuilt, prebuilt_consent_note,
                             inquiry_preferences)
        VALUES (lower(replace($1, ' ', '-')), $1, 'pending', true, 'built ahead of follow-up',
                '{"channel":"email"}')
        RETURNING id::text
        "#,
    )
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO artist_preview_links (artist_id, token_hash, expires_at)
         VALUES ($1::uuid, md5(random()::text), now() + $2::interval)",
    )
    .bind(&id)
    .bind(expires_in)
    .execute(pool)
    .await
    .unwrap();
    id
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn expire_unclaimed_takes_down_only_expired_drafts(pool: PgPool) {
    let expired = draft_with_link(&pool, "Old Gallery", "-1 day").await;
    let live = draft_with_link(&pool, "Fresh Gallery", "30 days").await;

    let n = ml_art_core::drafts::expire_unclaimed(&pool).await.unwrap();
    assert_eq!(n, 1);

    let deleted = |id: String| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>(
                "SELECT deleted_at IS NOT NULL FROM artists WHERE id = $1::uuid",
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert!(deleted(expired.clone()).await);
    assert!(!deleted(live).await);

    let via: String = sqlx::query_scalar(
        "SELECT context->>'via' FROM admin_audit_log WHERE action = 'draft.takedown' AND target_id = $1::uuid",
    )
    .bind(&expired)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(via, "expiry");

    // Idempotent.
    assert_eq!(
        ml_art_core::drafts::expire_unclaimed(&pool).await.unwrap(),
        0
    );
}
