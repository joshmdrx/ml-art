mod common;

use common::{app_keyword_only, get_json, MIGRATOR};
use serde_json::Value;
use sqlx::PgPool;

#[sqlx::test(migrator = "MIGRATOR")]
async fn health_returns_ok_and_db_true(pool: PgPool) {
    let app = app_keyword_only(pool);
    let (status, body): (_, Value) = get_json(app, "/v1/health").await;
    assert_eq!(status, 200);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["db"], true);
    // Disabled embedder by default in tests.
    assert_eq!(body["embedder_enabled"], false);
}

// T-094 — the keep-warm ping invokes the Lambda directly, without
// CloudFront's secret header. `/v1/live` must answer it; everything
// else must stay behind the gate.
#[sqlx::test(migrator = "MIGRATOR")]
async fn live_bypasses_cloudfront_gate_but_health_does_not(pool: PgPool) {
    let mut cfg = ml_art_core::config::Config::for_tests(String::new());
    cfg.cloudfront_shared_secret = Some("test-gate-secret".into());

    let app = common::app_with_postgres_jobs_cfg(pool.clone(), cfg.clone());
    let (status, body) = common::get_status(app, "/v1/live").await;
    assert_eq!(status, 204);
    assert!(body.is_empty());

    let app = common::app_with_postgres_jobs_cfg(pool, cfg);
    let (status, _) = common::get_status(app, "/v1/health").await;
    assert_eq!(status, 403);
}
