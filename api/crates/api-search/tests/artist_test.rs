mod common;

use common::{
    app_keyword_only, app_with_test_auth, get_json, get_json_authed, get_status, send_authed,
    MIGRATOR,
};
use serde::Deserialize;
use sqlx::PgPool;

#[derive(Deserialize, Debug)]
struct Artist {
    slug: String,
    display_name: String,
    bio: Option<String>,
    location: Option<String>,
    city: Option<String>,
    country: Option<String>,
    representative_image_urls: Vec<String>,
}

#[derive(Deserialize, Debug)]
struct Summary {
    title: Option<String>,
    artist_slug: String,
}

#[derive(Deserialize, Debug)]
struct Page {
    items: Vec<Summary>,
}

#[derive(Deserialize, Debug)]
struct Detail {
    artist: Artist,
    artworks: Page,
    #[serde(default)]
    locations: Vec<Location>,
}

#[derive(Deserialize, Debug)]
struct Location {
    kind: String,
    name: String,
    address: String,
    city: Option<String>,
    country: Option<String>,
    lat: Option<f64>,
    lng: Option<f64>,
    website_url: Option<String>,
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn artist_detail_happy_path(pool: PgPool) {
    let app = app_keyword_only(pool);
    let (status, detail): (_, Detail) = get_json(app, "/v1/artists/alice-test").await;
    assert_eq!(status, 200);
    assert_eq!(detail.artist.slug, "alice-test");
    assert_eq!(detail.artist.display_name, "Alice Test");
    assert_eq!(detail.artist.city.as_deref(), Some("London"));
    assert_eq!(detail.artist.country.as_deref(), Some("GB"));
    assert!(detail.artist.bio.is_some());
    // Alice has 2 published artworks; both must appear.
    assert_eq!(detail.artworks.items.len(), 2);
    for item in &detail.artworks.items {
        assert_eq!(item.artist_slug, "alice-test");
    }
    // Up to 3 representative URLs derived from the artworks' primaries.
    assert!(!detail.artist.representative_image_urls.is_empty());
    assert!(detail.artist.representative_image_urls.len() <= 3);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn artist_without_location_returns_nulls(pool: PgPool) {
    let app = app_keyword_only(pool);
    let (status, detail): (_, Detail) = get_json(app, "/v1/artists/carmen-test").await;
    assert_eq!(status, 200);
    assert!(detail.artist.location.is_none());
    assert!(detail.artist.city.is_none());
    assert!(detail.artist.country.is_none());
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn artist_artworks_exclude_drafts(pool: PgPool) {
    let app = app_keyword_only(pool);
    let (_, detail): (_, Detail) = get_json(app, "/v1/artists/carmen-test").await;
    // Carmen has 1 published + 1 draft. Draft must not appear.
    assert_eq!(detail.artworks.items.len(), 1);
    assert_eq!(
        detail.artworks.items[0].title.as_deref(),
        Some("Linocut Study")
    );
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn artist_missing_slug_is_404(pool: PgPool) {
    let app = app_keyword_only(pool);
    let (status, _) = get_status(app, "/v1/artists/does-not-exist").await;
    assert_eq!(status, 404);
}

// ─────────────────────────────────────────────────────────────────────────────
// T-038 — artist_locations on the artist detail payload
// ─────────────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn artist_detail_returns_geocoded_locations(pool: PgPool) {
    let app = app_keyword_only(pool);
    let (status, detail): (_, Detail) = get_json(app, "/v1/artists/alice-test").await;
    assert_eq!(status, 200);

    // Alice has 2 location rows in the fixture; only the geocoded gallery
    // row should appear on the public payload. The pre-geocode studio row
    // (lat/lng NULL) must be hidden.
    assert_eq!(detail.locations.len(), 1);
    let loc = &detail.locations[0];
    assert_eq!(loc.kind, "gallery");
    assert_eq!(loc.name, "Test Gallery London");
    assert_eq!(loc.address, "1 Test St, London EC1A 1AA");
    assert_eq!(loc.city.as_deref(), Some("London"));
    assert_eq!(loc.country.as_deref(), Some("GB"));
    assert!(loc.lat.is_some());
    assert!(loc.lng.is_some());
    assert_eq!(
        loc.website_url.as_deref(),
        Some("https://test-gallery.example")
    );
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn artist_detail_empty_locations_for_artist_without_any(pool: PgPool) {
    // Carmen has no `artist_locations` rows.
    let app = app_keyword_only(pool);
    let (status, detail): (_, Detail) = get_json(app, "/v1/artists/carmen-test").await;
    assert_eq!(status, 200);
    assert!(detail.locations.is_empty());
}

// ─────────────────────────────────────────────────────────────────────────────
// T-095 — paging a long profile, and a gallery's artist filter
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize, Debug)]
struct Creator {
    name: String,
    count: i64,
}

#[derive(Deserialize, Debug)]
struct PageWithCursor {
    items: Vec<Summary>,
    next_cursor: Option<String>,
}

#[derive(Deserialize, Debug)]
struct LongDetail {
    artworks: PageWithCursor,
    artwork_count: i64,
    creators: Vec<Creator>,
}

/// Alice becomes a gallery with 60 more published works: 40 credited to
/// "Ada Lane", 20 to "Ben Moss" (plus her 2 seeded, uncredited ones).
async fn long_gallery(pool: &PgPool) {
    sqlx::query("UPDATE artists SET entity_type = 'gallery' WHERE slug = 'alice-test'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        r#"
        INSERT INTO artworks (artist_id, title, currency, availability, status, published_at, creator_name)
        SELECT 'aaa11111-1111-1111-1111-111111111111', 'Work ' || n, 'GBP', 'available', 'published',
               now() - make_interval(mins => n),
               CASE WHEN n <= 40 THEN 'Ada Lane' ELSE 'Ben Moss' END
          FROM generate_series(1, 60) n
        "#,
    )
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn long_profiles_page_through_every_work(pool: PgPool) {
    long_gallery(&pool).await;
    let app = app_keyword_only(pool);
    let (status, d): (_, LongDetail) = get_json(app.clone(), "/v1/artists/alice-test").await;
    assert_eq!(status, 200);
    assert_eq!(d.artwork_count, 62);
    assert_eq!(d.artworks.items.len(), 24);
    let names: Vec<(&str, i64)> = d
        .creators
        .iter()
        .map(|c| (c.name.as_str(), c.count))
        .collect();
    assert_eq!(names, [("Ada Lane", 40), ("Ben Moss", 20)]);

    // Follow the cursor to the end: every work exactly once.
    let mut seen: Vec<String> = d
        .artworks
        .items
        .iter()
        .filter_map(|s| s.title.clone())
        .collect();
    let mut cursor = d.artworks.next_cursor;
    while let Some(c) = cursor {
        let (status, page): (_, PageWithCursor) = get_json(
            app.clone(),
            &format!("/v1/artists/alice-test/artworks?cursor={c}"),
        )
        .await;
        assert_eq!(status, 200);
        seen.extend(page.items.iter().filter_map(|s| s.title.clone()));
        cursor = page.next_cursor;
    }
    assert_eq!(seen.len(), 62);
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 62);

    // One artist's works only.
    let (_, page): (_, PageWithCursor) = get_json(
        app.clone(),
        "/v1/artists/alice-test/artworks?creator=Ben%20Moss",
    )
    .await;
    assert_eq!(page.items.len(), 20);
    assert!(page.next_cursor.is_none());

    let (status, _) = get_status(app, "/v1/artists/alice-test/artworks?cursor=!!").await;
    assert_eq!(status, 400);
}

#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn artist_pages_list_no_creators(pool: PgPool) {
    let app = app_keyword_only(pool);
    let (_, d): (_, LongDetail) = get_json(app, "/v1/artists/alice-test").await;
    assert_eq!(d.artwork_count, 2);
    assert!(d.creators.is_empty());
    assert!(d.artworks.next_cursor.is_none());
}

#[derive(Deserialize, Debug)]
struct CreatorsList {
    items: Vec<CreatorRow>,
}

#[derive(Deserialize, Debug)]
struct CreatorRow {
    name: String,
    count: i64,
}

const ALICE: &str = "test-user_test_alice";

/// T-096 — a gallery owner puts its artists in their own order; names it
/// leaves out follow by number of works, and stale names are dropped.
#[sqlx::test(migrator = "MIGRATOR", fixtures("seed"))]
async fn gallery_owners_order_their_artists(pool: PgPool) {
    long_gallery(&pool).await;
    sqlx::query(
        "INSERT INTO artworks (artist_id, title, currency, availability, status, creator_name)
         VALUES ('aaa11111-1111-1111-1111-111111111111', 'Sketch', 'GBP', 'available', 'draft', 'Cy Rowe')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let app = app_with_test_auth(pool.clone());

    // Default: most works first, draft works' artists included in the studio.
    let (status, list): (_, CreatorsList) =
        get_json_authed(app.clone(), "/v1/studio/creators", ALICE).await;
    assert_eq!(status, 200);
    let names: Vec<_> = list
        .items
        .iter()
        .map(|c| (c.name.as_str(), c.count))
        .collect();
    assert_eq!(names, [("Ada Lane", 40), ("Ben Moss", 20), ("Cy Rowe", 1)]);

    let (status, body) = send_authed(
        app.clone(),
        "PUT",
        "/v1/studio/creators/order",
        ALICE,
        Some(r#"{"names":["Cy Rowe","Nobody","Ben Moss","Cy Rowe"]}"#),
    )
    .await;
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    let list: CreatorsList = serde_json::from_slice(&body).unwrap();
    let names: Vec<_> = list.items.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Cy Rowe", "Ben Moss", "Ada Lane"]);
    let stored: Vec<String> =
        sqlx::query_scalar("SELECT unnest(creator_order) FROM artists WHERE slug = 'alice-test'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(stored, ["Cy Rowe", "Ben Moss"]);

    // The public page follows it (Cy Rowe's only work is a draft, so not shown).
    let (_, d): (_, LongDetail) = get_json(app.clone(), "/v1/artists/alice-test").await;
    let names: Vec<_> = d.creators.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Ben Moss", "Ada Lane"]);

    let too_many = serde_json::json!({ "names": vec!["x"; 1001] }).to_string();
    let (status, _) = send_authed(
        app.clone(),
        "PUT",
        "/v1/studio/creators/order",
        ALICE,
        Some(&too_many),
    )
    .await;
    assert_eq!(status, 400);

    let (status, _) = send_authed(
        app,
        "PUT",
        "/v1/studio/creators/order",
        "",
        Some(r#"{"names":[]}"#),
    )
    .await;
    assert_eq!(status, 401);
}
