//! T-095 — shop import: `/v1/studio/shop/*` plus the `ShopImportRun` /
//! `ShopImportItem` jobs, end to end against Postgres.
//!
//! The network is a `Fetcher::fixed` map (a Big Cartel feed plus one
//! JPEG), the bucket is the in-memory `ObjectStore`, and the embedder
//! returns a fixed vector. Jobs are drained by hand with the same deps,
//! the way the worker would run them.

mod common;

use std::collections::HashMap;

use common::{app_with_fetcher, send_authed, MIGRATOR};
use ml_art_core::{
    emails::EmailClient,
    embedder::Embedder,
    geocoding::GeocodingClient,
    jobs::{self, JobEvent, JobsBackend, JobsDeps},
    object_store::{ObjectStore, Retention},
    safe_fetch::Fetcher,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

const ALICE: &str = "test-user_test_alice";
const ALICE_ARTIST: &str = "aaa11111-1111-1111-1111-111111111111";
const SHOP: &str = "https://g46.bigcartel.com";
const IMG: &str = "https://assets.bigcartel.com/p/1/IMG.JPG?auto=format&fit=max&w=1600&h=1600";

/// A tiny but valid JPEG header is enough: the importer sniffs the
/// magic bytes and the in-memory store doesn't decode.
fn jpeg() -> Vec<u8> {
    vec![
        0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F', 0, 1,
    ]
}

fn feed(products: Value) -> HashMap<String, (String, Vec<u8>)> {
    let mut m = HashMap::new();
    let j = |v: &Value| {
        (
            "application/json".to_string(),
            serde_json::to_vec(v).unwrap(),
        )
    };
    m.insert(format!("{SHOP}/products.json"), j(&products));
    m.insert(
        format!("{SHOP}/store.json"),
        j(&json!({"currency": {"code": "GBP"}})),
    );
    m.insert(IMG.to_string(), ("image/jpeg".to_string(), jpeg()));
    m
}

fn products() -> Value {
    json!([
        {
            "id": 1, "name": "‘Vessels’, 2026 - Isabella Dyson", "permalink": "vessels",
            "url": "/product/vessels", "status": "active", "price": 550.0,
            "description": "Acrylic on canvas\r\n40 x 60 x 4 cm",
            "images": [{"url": "https://assets.bigcartel.com/p/1/IMG.JPG?auto=format&w=1000"}],
            "categories": []
        },
        {
            "id": 2, "name": "‘The Hat Shop’, Krakov, 2000 - NICHOLAS HOPKINS", "permalink": "hat",
            "url": "/product/hat", "status": "sold-out", "price": 900.0,
            "description": "Silver Gelatin Print\r\n32 x 42 cm",
            "images": [{"url": "https://assets.bigcartel.com/p/1/IMG.JPG?auto=format&w=1000"}],
            "categories": []
        },
        {
            "id": 3, "name": "STRANGE LOVE", "permalink": "book", "url": "/product/book",
            "status": "active", "price": 40.0,
            "description": "Published by Setanta Books\r\nHardback",
            "images": [{"url": "https://assets.bigcartel.com/p/1/IMG.JPG?auto=format&w=1000"}],
            "categories": [{"name": "Books"}]
        }
    ])
}

/// (title, creator_name, status, availability, dimensions, price_cents)
type ImportedRow = (
    String,
    Option<String>,
    String,
    String,
    Option<Value>,
    Option<i64>,
);

fn deps(pool: &PgPool, fetcher: Fetcher, store: ObjectStore) -> JobsDeps {
    JobsDeps {
        pool: pool.clone(),
        geocoder: GeocodingClient::for_tests(vec![]),
        emails: EmailClient::for_tests(),
        moderation: ml_art_core::moderation::ModerationClient::disabled(),
        web_base_url: "https://test.example.com".into(),
        anon_cookie_secret: "test-cookie-secret".into(),
        reply_email_domain: "reply.test.example.com".into(),
        jobs: JobsBackend::postgres(pool.clone()),
        fetcher,
        object_store: store,
        embedder: Embedder::with_fixed_vector(
            pool.clone(),
            "jina-clip-v2".into(),
            "1".into(),
            pgvector::Vector::from(vec![0.1_f32; 1024]),
        ),
    }
}

/// Run queued shop-import jobs until none are left. Moderation jobs are
/// left alone (they're covered by their own tests).
async fn drain(pool: &PgPool, deps: &JobsDeps) {
    for _ in 0..50 {
        let Some(job) = jobs::postgres::claim_one(pool).await.unwrap() else {
            return;
        };
        let event = jobs::postgres::decode(&job).unwrap();
        if matches!(
            event,
            JobEvent::ShopImportRun { .. } | JobEvent::ShopImportItem { .. }
        ) {
            jobs::handle(event, deps).await.unwrap();
        }
        jobs::postgres::mark_done(pool, job.id).await.unwrap();
    }
    panic!("jobs never drained");
}

async fn make_gallery(pool: &PgPool) {
    sqlx::query("UPDATE artists SET entity_type = 'gallery' WHERE id = $1::uuid")
        .bind(ALICE_ARTIST)
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn preview_reads_the_shop_and_credits_artists_for_galleries(pool: PgPool) {
    make_gallery(&pool).await;
    let app = app_with_fetcher(
        pool,
        Fetcher::fixed(feed(products())),
        ObjectStore::for_tests("uploads"),
    );
    let (status, body) = send_authed(
        app,
        "POST",
        "/v1/studio/shop/preview",
        ALICE,
        Some(r#"{"url":"g46.bigcartel.com"}"#),
    )
    .await;
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["platform"], "bigcartel");
    assert_eq!(v["shop_url"], SHOP);
    assert_eq!(v["product_count"], 3);
    assert_eq!(v["sold_out_count"], 1);
    assert_eq!(v["credits_artists"], true);
    assert_eq!(v["samples"][0]["title"], "Vessels");
    assert_eq!(v["samples"][0]["creator_name"], "Isabella Dyson");
    assert_eq!(v["samples"][1]["creator_name"], "Nicholas Hopkins");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn preview_explains_a_page_with_no_shop(pool: PgPool) {
    let mut m = HashMap::new();
    m.insert(
        "https://nothing.example.com/".into(),
        ("text/html".into(), b"<p>hello</p>".to_vec()),
    );
    let app = app_with_fetcher(pool, Fetcher::fixed(m), ObjectStore::for_tests("uploads"));
    let (status, body) = send_authed(
        app,
        "POST",
        "/v1/studio/shop/preview",
        ALICE,
        Some(r#"{"url":"https://nothing.example.com"}"#),
    )
    .await;
    assert_eq!(status, 400);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert!(
        v["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("find a shop"),
        "{v}"
    );
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn import_requires_rights_confirmation(pool: PgPool) {
    let app = app_with_fetcher(
        pool,
        Fetcher::fixed(feed(products())),
        ObjectStore::for_tests("uploads"),
    );
    let (status, _) = send_authed(
        app,
        "POST",
        "/v1/studio/shop/import",
        ALICE,
        Some(r#"{"url":"g46.bigcartel.com"}"#),
    )
    .await;
    assert_eq!(status, 400);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn import_creates_drafts_with_images_and_credits_then_publishes(pool: PgPool) {
    make_gallery(&pool).await;
    let fetcher = Fetcher::fixed(feed(products()));
    let store = ObjectStore::for_tests("uploads");
    let app = app_with_fetcher(pool.clone(), fetcher.clone(), store.clone());

    let (status, body) = send_authed(
        app.clone(),
        "POST",
        "/v1/studio/shop/import",
        ALICE,
        Some(r#"{"url":"g46.bigcartel.com","rights_confirmed":true,"sync_enabled":true}"#),
    )
    .await;
    assert_eq!(status, 202, "{}", String::from_utf8_lossy(&body));

    let d = deps(&pool, fetcher, store.clone());
    drain(&pool, &d).await;

    // Two artworks (the book is skipped), as drafts, credited.
    let rows: Vec<ImportedRow> = sqlx::query_as(
        r#"
        SELECT title, creator_name, status, availability, dimensions, price_cents
          FROM artworks WHERE shop_source_id IS NOT NULL ORDER BY shop_product_id
        "#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, "Vessels");
    assert_eq!(rows[0].1.as_deref(), Some("Isabella Dyson"));
    assert_eq!(rows[0].2, "draft");
    assert_eq!(rows[0].3, "available");
    assert_eq!(rows[0].5, Some(55000));
    let dims = rows[0].4.as_ref().expect("dimensions from the description");
    assert_eq!(
        (
            dims["width"].as_i64(),
            dims["height"].as_i64(),
            dims["depth"].as_i64()
        ),
        (Some(40), Some(60), Some(4))
    );
    assert_eq!(rows[1].1.as_deref(), Some("Nicholas Hopkins"));
    assert_eq!(rows[1].3, "sold");

    // Each has a primary image stored permanently, an embedding, and a
    // moderation job queued.
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT ai.s3_key FROM artwork_images ai JOIN artworks a ON a.id = ai.artwork_id WHERE a.shop_source_id IS NOT NULL AND ai.is_primary",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(keys.len(), 2);
    for k in &keys {
        assert!(k.starts_with("uploads/shop/"), "{k}");
        assert_eq!(store.test_retention(k), Some(Retention::Attached));
    }
    let embedded: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM artwork_embeddings e JOIN artworks a ON a.id = e.artwork_id WHERE a.shop_source_id IS NOT NULL",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(embedded, 2);
    let moderation: i64 =
        sqlx::query_scalar("SELECT count(*) FROM jobs WHERE kind = 'artwork_image_moderate'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(moderation, 2);

    // Status shows the finished run, the skip, and two drafts to publish.
    let (status, body) = send_authed(app.clone(), "GET", "/v1/studio/shop", ALICE, None).await;
    assert_eq!(status, 200);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["source"]["sync_enabled"], true);
    assert_eq!(v["latest_run"]["status"], "done");
    assert_eq!(v["latest_run"]["created"], 2);
    assert_eq!(v["latest_run"]["skipped"], 1);
    assert_eq!(v["draft_count"], 2);

    let (status, body) =
        send_authed(app.clone(), "POST", "/v1/studio/shop/publish", ALICE, None).await;
    assert_eq!(status, 200);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["published"], 2);

    // Gallery credit shows on the public artwork page.
    let id: Uuid = sqlx::query_scalar("SELECT id FROM artworks WHERE title = 'Vessels'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (status, body) = send_authed(app, "GET", &format!("/v1/artworks/{id}"), ALICE, None).await;
    assert_eq!(status, 200);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["creator_name"], "Isabella Dyson");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn sync_updates_price_and_sold_status_and_archives_removed_products(pool: PgPool) {
    make_gallery(&pool).await;
    let store = ObjectStore::for_tests("uploads");
    let fetcher = Fetcher::fixed(feed(products()));
    let app = app_with_fetcher(pool.clone(), fetcher.clone(), store.clone());
    let (status, _) = send_authed(
        app,
        "POST",
        "/v1/studio/shop/import",
        ALICE,
        Some(r#"{"url":"g46.bigcartel.com","rights_confirmed":true,"sync_enabled":true}"#),
    )
    .await;
    assert_eq!(status, 202);
    drain(&pool, &deps(&pool, fetcher, store.clone())).await;

    // The shop changes: Vessels sells and goes up in price, the Hat Shop
    // listing is taken down. The owner also edited Vessels' title; the
    // sync must leave that alone.
    sqlx::query("UPDATE artworks SET title = 'Vessels (green)' WHERE title = 'Vessels'")
        .execute(&pool)
        .await
        .unwrap();
    let mut changed = products();
    changed[0]["status"] = json!("sold-out");
    changed[0]["price"] = json!(600.0);
    let changed = json!([changed[0].clone(), changed[2].clone()]);
    let fetcher = Fetcher::fixed(feed(changed));
    let d = deps(&pool, fetcher, store);

    let source_id: Uuid = sqlx::query_scalar("SELECT id FROM shop_sources")
        .fetch_one(&pool)
        .await
        .unwrap();
    ml_art_core::shop_import::jobs::start_run(&pool, &d.jobs, source_id, "sync", false)
        .await
        .unwrap();
    drain(&pool, &d).await;

    let vessels: (String, String, Option<i64>) = sqlx::query_as(
        "SELECT title, availability, price_cents FROM artworks WHERE shop_product_id = '1'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        vessels,
        (
            "Vessels (green)".to_string(),
            "sold".to_string(),
            Some(60000)
        )
    );
    let hat: String = sqlx::query_scalar("SELECT status FROM artworks WHERE shop_product_id = '2'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(hat, "archived");
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn artist_pages_get_no_credit_and_studio_can_set_one(pool: PgPool) {
    // Alice is an artist (the seed default): the work is hers, no credit.
    let store = ObjectStore::for_tests("uploads");
    let fetcher = Fetcher::fixed(feed(products()));
    let app = app_with_fetcher(pool.clone(), fetcher.clone(), store.clone());
    let (status, _) = send_authed(
        app.clone(),
        "POST",
        "/v1/studio/shop/import",
        ALICE,
        Some(r#"{"url":"g46.bigcartel.com","rights_confirmed":true}"#),
    )
    .await;
    assert_eq!(status, 202);
    drain(&pool, &deps(&pool, fetcher, store)).await;
    let credits: i64 =
        sqlx::query_scalar("SELECT count(*) FROM artworks WHERE creator_name IS NOT NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(credits, 0);

    // The studio PATCH sets and clears the credit.
    let id: Uuid = sqlx::query_scalar("SELECT id FROM artworks WHERE shop_product_id = '1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let uri = format!("/v1/studio/artworks/{id}");
    let (status, _) = send_authed(
        app.clone(),
        "PATCH",
        &uri,
        ALICE,
        Some(r#"{"creator_name":"  Ana Silva "}"#),
    )
    .await;
    assert_eq!(status, 200);
    let (_, body) = send_authed(app.clone(), "GET", &uri, ALICE, None).await;
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["creator_name"], "Ana Silva");
    assert_eq!(v["from_shop"], true);
    let (status, _) = send_authed(
        app.clone(),
        "PATCH",
        &uri,
        ALICE,
        Some(r#"{"creator_name":null}"#),
    )
    .await;
    assert_eq!(status, 200);
    let (_, body) = send_authed(app, "GET", &uri, ALICE, None).await;
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["creator_name"], Value::Null);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn a_second_import_while_one_runs_is_refused(pool: PgPool) {
    let app = app_with_fetcher(
        pool,
        Fetcher::fixed(feed(products())),
        ObjectStore::for_tests("uploads"),
    );
    let body = r#"{"url":"g46.bigcartel.com","rights_confirmed":true}"#;
    let (status, _) = send_authed(
        app.clone(),
        "POST",
        "/v1/studio/shop/import",
        ALICE,
        Some(body),
    )
    .await;
    assert_eq!(status, 202);
    let (status, _) = send_authed(app, "POST", "/v1/studio/shop/import", ALICE, Some(body)).await;
    assert_eq!(status, 409);
}

/// Jina rate-limits a 400-work import. The work must still come in with
/// its picture; the embedding is retried later by a paced job.
#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn a_rate_limited_embedding_is_deferred_not_failed(pool: PgPool) {
    make_gallery(&pool).await;
    let fetcher = Fetcher::fixed(feed(products()));
    let store = ObjectStore::for_tests("uploads");
    let app = app_with_fetcher(pool.clone(), fetcher.clone(), store.clone());
    let (status, _) = send_authed(
        app,
        "POST",
        "/v1/studio/shop/import",
        ALICE,
        Some(r#"{"url":"g46.bigcartel.com","rights_confirmed":true}"#),
    )
    .await;
    assert_eq!(status, 202);

    let mut d = deps(&pool, fetcher, store);
    d.embedder = Embedder::rate_limited_for_tests(pool.clone());
    drain(&pool, &d).await;

    let statuses: Vec<String> =
        sqlx::query_scalar("SELECT status FROM shop_import_items ORDER BY status")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(statuses, ["created", "created", "skipped"]);
    let (images, embeddings): (i64, i64) = sqlx::query_as(
        r#"
        SELECT (SELECT count(*) FROM artwork_images ai JOIN artworks a ON a.id = ai.artwork_id
                 WHERE a.shop_source_id IS NOT NULL),
               (SELECT count(*) FROM artwork_embeddings e JOIN artworks a ON a.id = e.artwork_id
                 WHERE a.shop_source_id IS NOT NULL)
        "#,
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((images, embeddings), (2, 0));

    // One embed retry per work, held back so they don't burst again.
    let held: Vec<(Value, bool)> = sqlx::query_as(
        "SELECT payload, next_run_at > now() + interval '30 seconds' FROM jobs WHERE kind = 'shop_import_embed'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(held.len(), 2);
    assert!(held.iter().all(|(_, later)| *later));

    // The retry reads the stored copy back over HTTP, as Jina would.
    let artwork_id: Uuid = serde_json::from_value(held[0].0["artwork_id"].clone()).unwrap();
    let key: String = sqlx::query_scalar(
        "SELECT s3_key FROM artwork_images WHERE artwork_id = $1 AND is_primary",
    )
    .bind(artwork_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut stored = HashMap::new();
    stored.insert(
        d.object_store.public_url(&key),
        ("image/jpeg".to_string(), jpeg()),
    );
    d.fetcher = Fetcher::fixed(stored);

    // Still limited: the retry re-queues itself with the next attempt.
    jobs::handle(
        JobEvent::ShopImportEmbed {
            artwork_id,
            attempt: 0,
        },
        &d,
    )
    .await
    .unwrap();
    let attempts: Vec<i64> = sqlx::query_scalar(
        "SELECT (payload->>'attempt')::bigint FROM jobs WHERE kind = 'shop_import_embed' AND payload->>'artwork_id' = $1 ORDER BY 1",
    )
    .bind(artwork_id.to_string())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(attempts, [0, 1]);

    // The limit lifts: the retry embeds from the stored copy.
    d.embedder = Embedder::with_fixed_vector(
        pool.clone(),
        "jina-clip-v2".into(),
        "1".into(),
        pgvector::Vector::from(vec![0.1_f32; 1024]),
    );
    jobs::handle(
        JobEvent::ShopImportEmbed {
            artwork_id,
            attempt: 1,
        },
        &d,
    )
    .await
    .unwrap();
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM artwork_embeddings WHERE artwork_id = $1")
            .bind(artwork_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(n, 1);
}

/// The owner's changes in Wander survive the daily sync: a deleted work
/// stays deleted, a price set in the studio stays, a work sold through
/// Wander stays sold. A listing that leaves the shop and comes back
/// returns as it was.
#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn sync_keeps_owner_edits_and_restores_relisted_works(pool: PgPool) {
    make_gallery(&pool).await;
    let store = ObjectStore::for_tests("uploads");
    let fetcher = Fetcher::fixed(feed(products()));
    let app = app_with_fetcher(pool.clone(), fetcher.clone(), store.clone());
    let (status, _) = send_authed(
        app.clone(),
        "POST",
        "/v1/studio/shop/import",
        ALICE,
        Some(r#"{"url":"g46.bigcartel.com","rights_confirmed":true,"sync_enabled":true}"#),
    )
    .await;
    assert_eq!(status, 202);
    drain(&pool, &deps(&pool, fetcher, store.clone())).await;
    let source_id: Uuid = sqlx::query_scalar("SELECT id FROM shop_sources")
        .fetch_one(&pool)
        .await
        .unwrap();
    let id_of = |pid: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM artworks WHERE shop_product_id = $1 ORDER BY created_at DESC LIMIT 1",
            )
            .bind(pid)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let vessels = id_of("1").await;
    let hat = id_of("2").await;

    // The owner reprices Vessels in the studio and deletes the Hat Shop.
    let (s, _) = send_authed(
        app.clone(),
        "PATCH",
        &format!("/v1/studio/artworks/{vessels}"),
        ALICE,
        Some(r#"{"price_cents":48000}"#),
    )
    .await;
    assert_eq!(s, 200);
    let (s, _) = send_authed(
        app.clone(),
        "DELETE",
        &format!("/v1/studio/artworks/{hat}"),
        ALICE,
        None,
    )
    .await;
    assert!(s.is_success(), "{s}");

    let sync = |feed_now: Value| {
        let pool = pool.clone();
        let store = store.clone();
        async move {
            let d = deps(&pool, Fetcher::fixed(feed(feed_now)), store);
            ml_art_core::shop_import::jobs::start_run(&pool, &d.jobs, source_id, "sync", false)
                .await
                .unwrap();
            drain(&pool, &d).await;
        }
    };

    // The shop raises Vessels to £600: Wander keeps the owner's £480.
    let mut p = products();
    p[0]["price"] = json!(600.0);
    sync(p.clone()).await;
    let (price, n_hat): (Option<i64>, i64) = sqlx::query_as(
        "SELECT (SELECT price_cents FROM artworks WHERE id = $1), \
                (SELECT count(*) FROM artworks WHERE shop_product_id = '2' AND deleted_at IS NULL)",
    )
    .bind(vessels)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(price, Some(48000), "the owner's price stays");
    assert_eq!(n_hat, 0, "a deleted work isn't imported again");

    // Vessels sells through Wander; the shop still lists it.
    sqlx::query("UPDATE artworks SET availability = 'sold' WHERE id = $1")
        .bind(vessels)
        .execute(&pool)
        .await
        .unwrap();
    sync(p.clone()).await;
    let avail: String = sqlx::query_scalar("SELECT availability FROM artworks WHERE id = $1")
        .bind(vessels)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(avail, "sold");

    // Vessels leaves the shop (archived), then comes back (restored).
    sync(json!([p[1].clone(), p[2].clone()])).await;
    let st: (String, Option<String>) =
        sqlx::query_as("SELECT status, shop_archived_from FROM artworks WHERE id = $1")
            .bind(vessels)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(st, ("archived".to_string(), Some("draft".to_string())));
    sync(p).await;
    let st: String = sqlx::query_scalar("SELECT status FROM artworks WHERE id = $1")
        .bind(vessels)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(st, "draft");
}
