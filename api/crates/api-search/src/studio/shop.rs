//! `/v1/studio/shop` — import works from the page's online shop and keep
//! them in sync (T-095).
//!
//! Flow in the studio: paste an address → `POST /preview` reads the shop
//! and shows what it found → `POST /import` (with the rights box ticked)
//! saves the shop and starts a run → `GET` polls progress → `POST
//! /publish` puts the imported drafts live in one go. `PATCH` turns the
//! daily sync on or off; `DELETE` disconnects the shop (imported works
//! stay, they just stop syncing).
//!
//! The same endpoints serve an admin building an unclaimed draft page:
//! `current_artist_id` resolves to the draft they're editing (T-086).
//!
//! The import itself runs in the jobs queue (`core::shop_import::jobs`);
//! these handlers only read the feed once for the preview, write the
//! source row and enqueue.

use axum::{extract::State, http::StatusCode, Json};
use chrono::{DateTime, Utc};
use ml_art_core::{
    error::ApiError,
    shop_import::{self, jobs::start_run, parse::parse_product, ImportError, Platform},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

use crate::extractors::AuthedUser;
use crate::studio::current_artist_id;
use crate::AppState;

const MAX_URL_LEN: usize = 500;
const SAMPLE_COUNT: usize = 8;

fn import_error(e: ImportError) -> ApiError {
    ApiError::BadRequest(e.to_string())
}

fn check_url(url: &str) -> Result<&str, ApiError> {
    let url = url.trim();
    if url.is_empty() {
        return Err(ApiError::BadRequest("Enter your shop's address.".into()));
    }
    if url.len() > MAX_URL_LEN {
        return Err(ApiError::BadRequest("That address is too long.".into()));
    }
    Ok(url)
}

// ─────────────────────────────────────────────────────────────────────────────
// POST /v1/studio/shop/preview
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct PreviewBody {
    pub url: String,
}

#[derive(Debug, Serialize)]
pub struct PreviewSample {
    pub title: String,
    pub creator_name: Option<String>,
    pub year_created: Option<i32>,
    pub medium: Option<String>,
    pub price_cents: Option<i64>,
    pub currency: String,
    pub sold_out: bool,
    pub image_url: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PreviewResponse {
    pub platform: Platform,
    pub platform_label: &'static str,
    pub shop_url: String,
    pub currency: String,
    pub product_count: usize,
    pub sold_out_count: usize,
    pub without_images: usize,
    pub truncated: bool,
    /// Whether artist credits will be set (gallery pages only).
    pub credits_artists: bool,
    pub samples: Vec<PreviewSample>,
}

pub async fn preview(
    State(state): State<Arc<AppState>>,
    AuthedUser(user): AuthedUser,
    Json(body): Json<PreviewBody>,
) -> Result<Json<PreviewResponse>, ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;
    let url = check_url(&body.url)?;
    let shop = shop_import::discover(&state.fetcher, url)
        .await
        .map_err(import_error)?;
    let is_gallery = is_gallery(&state, artist_id).await?;

    let samples = shop
        .products
        .iter()
        .filter(|p| !p.image_urls.is_empty())
        .take(SAMPLE_COUNT)
        .map(|p| {
            let parsed = parse_product(p);
            PreviewSample {
                title: parsed.title,
                creator_name: if is_gallery {
                    parsed.creator_name
                } else {
                    None
                },
                year_created: parsed.year_created,
                medium: parsed.medium,
                price_cents: p.price_cents,
                currency: p.currency.clone(),
                sold_out: p.sold_out,
                image_url: p.image_urls.first().cloned(),
            }
        })
        .collect();

    Ok(Json(PreviewResponse {
        platform: shop.platform,
        platform_label: shop.platform.label(),
        shop_url: shop.shop_url,
        currency: shop.currency,
        product_count: shop.products.len(),
        sold_out_count: shop.products.iter().filter(|p| p.sold_out).count(),
        without_images: shop
            .products
            .iter()
            .filter(|p| p.image_urls.is_empty())
            .count(),
        truncated: shop.truncated,
        credits_artists: is_gallery,
        samples,
    }))
}

async fn is_gallery(state: &AppState, artist_id: Uuid) -> Result<bool, ApiError> {
    let t: Option<String> = sqlx::query_scalar("SELECT entity_type FROM artists WHERE id = $1")
        .bind(artist_id)
        .fetch_optional(&state.pool)
        .await?;
    Ok(t.as_deref() == Some("gallery"))
}

// ─────────────────────────────────────────────────────────────────────────────
// POST /v1/studio/shop/import
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct ImportBody {
    pub url: String,
    /// "This is my shop, or I have the shop's permission to list its
    /// works." Required.
    #[serde(default)]
    pub rights_confirmed: bool,
    /// Keep prices and sold status in step daily.
    #[serde(default)]
    pub sync_enabled: bool,
    /// Imported works go live straight away rather than as drafts.
    #[serde(default)]
    pub publish: bool,
}

#[derive(Debug, Serialize)]
pub struct ImportResponse {
    pub run_id: Uuid,
}

pub async fn import(
    State(state): State<Arc<AppState>>,
    AuthedUser(user): AuthedUser,
    Json(body): Json<ImportBody>,
) -> Result<(StatusCode, Json<ImportResponse>), ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;
    if !body.rights_confirmed {
        return Err(ApiError::BadRequest(
            "Confirm this is your shop, or that you have permission to list its works.".into(),
        ));
    }
    let url = check_url(&body.url)?;
    let shop = shop_import::discover(&state.fetcher, url)
        .await
        .map_err(import_error)?;
    if shop.products.is_empty() {
        return Err(ApiError::BadRequest(
            "That shop has no products to import.".into(),
        ));
    }

    let mut tx = state.pool.begin().await?;
    let existing: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, shop_url FROM shop_sources WHERE artist_id = $1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(artist_id)
    .fetch_optional(&mut *tx)
    .await?;
    let source_id = match existing {
        Some((id, ref shop_url)) if *shop_url == shop.shop_url => {
            let busy: bool = sqlx::query_scalar(
                r#"
                SELECT EXISTS (
                    SELECT 1 FROM shop_import_runs
                     WHERE source_id = $1
                       AND (status = 'queued'
                            OR (status = 'running' AND started_at > now() - interval '30 minutes'))
                )
                "#,
            )
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            if busy {
                return Err(ApiError::Conflict(
                    "An import from this shop is already running.".into(),
                ));
            }
            sqlx::query(
                r#"
                UPDATE shop_sources
                   SET platform = $2, feed_url = $3, currency = $4, sync_enabled = $5,
                       publish_new = $6, rights_confirmed_by = $7, rights_confirmed_at = now(),
                       updated_at = now()
                 WHERE id = $1
                "#,
            )
            .bind(id)
            .bind(shop.platform.as_str())
            .bind(&shop.feed_url)
            .bind(&shop.currency)
            .bind(body.sync_enabled)
            .bind(body.publish)
            .bind(user.id)
            .execute(&mut *tx)
            .await?;
            id
        }
        other => {
            // A different shop replaces the old one. Works imported from
            // the old shop stay on the page; they just stop syncing.
            if let Some((old, _)) = other {
                sqlx::query(
                    "UPDATE shop_sources SET deleted_at = now(), updated_at = now() WHERE id = $1",
                )
                .bind(old)
                .execute(&mut *tx)
                .await?;
            }
            sqlx::query_scalar(
                r#"
                INSERT INTO shop_sources (
                    artist_id, platform, shop_url, feed_url, currency, sync_enabled,
                    publish_new, rights_confirmed_by, rights_confirmed_at
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now())
                RETURNING id
                "#,
            )
            .bind(artist_id)
            .bind(shop.platform.as_str())
            .bind(&shop.shop_url)
            .bind(&shop.feed_url)
            .bind(&shop.currency)
            .bind(body.sync_enabled)
            .bind(body.publish)
            .bind(user.id)
            .fetch_one(&mut *tx)
            .await?
        }
    };
    tx.commit().await?;

    let run_id = start_run(&state.pool, &state.jobs, source_id, "manual", body.publish)
        .await
        .map_err(ApiError::Internal)?;
    Ok((StatusCode::ACCEPTED, Json(ImportResponse { run_id })))
}

// ─────────────────────────────────────────────────────────────────────────────
// GET /v1/studio/shop
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct SourceView {
    pub id: Uuid,
    pub platform: String,
    pub shop_url: String,
    pub sync_enabled: bool,
    pub publish_new: bool,
    pub last_synced_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct RunView {
    pub id: Uuid,
    pub trigger: String,
    pub status: String,
    pub total: i32,
    pub created: i64,
    pub updated: i64,
    pub unchanged: i64,
    pub skipped: i64,
    pub failed: i64,
    pub pending: i64,
    pub error: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct FailedItem {
    pub name: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ShopStatus {
    pub source: Option<SourceView>,
    pub latest_run: Option<RunView>,
    pub failures: Vec<FailedItem>,
    /// Imported works still in draft that have an image (what
    /// "Publish imported works" would put live).
    pub draft_count: i64,
    pub imported_count: i64,
}

pub async fn status(
    State(state): State<Arc<AppState>>,
    AuthedUser(user): AuthedUser,
) -> Result<Json<ShopStatus>, ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;
    let source: Option<SourceView> = sqlx::query_as(
        r#"
        SELECT id, platform, shop_url, sync_enabled, publish_new, last_synced_at
          FROM shop_sources WHERE artist_id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(artist_id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(source) = source else {
        return Ok(Json(ShopStatus {
            source: None,
            latest_run: None,
            failures: vec![],
            draft_count: 0,
            imported_count: 0,
        }));
    };
    let latest_run: Option<RunView> = sqlx::query_as(
        r#"
        SELECT r.id, r.trigger, r.started_at, r.finished_at,
               -- A run still "running" after half an hour lost jobs on
               -- the way (Lambda timeouts, DLQ). Say so, so the owner can
               -- import again rather than wait forever.
               CASE WHEN r.status = 'running' AND r.started_at < now() - interval '30 minutes'
                    THEN 'failed' ELSE r.status END AS status,
               CASE WHEN r.status = 'running' AND r.started_at < now() - interval '30 minutes'
                    THEN 'The import stopped before finishing. Import again to pick up the rest.'
                    ELSE r.error END AS error,
               r.total,
               COUNT(*) FILTER (WHERE i.status = 'created')   AS created,
               COUNT(*) FILTER (WHERE i.status = 'updated')   AS updated,
               COUNT(*) FILTER (WHERE i.status = 'unchanged') AS unchanged,
               COUNT(*) FILTER (WHERE i.status = 'skipped')   AS skipped,
               COUNT(*) FILTER (WHERE i.status = 'failed')    AS failed,
               COUNT(*) FILTER (WHERE i.status = 'pending')   AS pending
          FROM shop_import_runs r
          LEFT JOIN shop_import_items i ON i.run_id = r.id
         WHERE r.source_id = $1
         GROUP BY r.id
         ORDER BY r.created_at DESC
         LIMIT 1
        "#,
    )
    .bind(source.id)
    .fetch_optional(&state.pool)
    .await?;
    let failures: Vec<FailedItem> = match &latest_run {
        Some(r) if r.failed > 0 => {
            sqlx::query_as(
                r#"
                SELECT payload->>'name' AS name, error
                  FROM shop_import_items
                 WHERE run_id = $1 AND status = 'failed'
                 ORDER BY updated_at
                 LIMIT 20
                "#,
            )
            .bind(r.id)
            .fetch_all(&state.pool)
            .await?
        }
        _ => vec![],
    };
    let (imported_count, draft_count): (i64, i64) = sqlx::query_as(
        r#"
        SELECT COUNT(*),
               COUNT(*) FILTER (
                   WHERE a.status = 'draft'
                     AND EXISTS (SELECT 1 FROM artwork_images ai WHERE ai.artwork_id = a.id AND ai.is_primary)
               )
          FROM artworks a
         WHERE a.artist_id = $1 AND a.shop_source_id = $2 AND a.deleted_at IS NULL
        "#,
    )
    .bind(artist_id)
    .bind(source.id)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(ShopStatus {
        source: Some(source),
        latest_run,
        failures,
        draft_count,
        imported_count,
    }))
}

// ─────────────────────────────────────────────────────────────────────────────
// PATCH /v1/studio/shop · DELETE /v1/studio/shop
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct PatchBody {
    #[serde(default)]
    pub sync_enabled: Option<bool>,
    #[serde(default)]
    pub publish_new: Option<bool>,
}

pub async fn patch(
    State(state): State<Arc<AppState>>,
    AuthedUser(user): AuthedUser,
    Json(body): Json<PatchBody>,
) -> Result<StatusCode, ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;
    let res = sqlx::query(
        r#"
        UPDATE shop_sources
           SET sync_enabled = COALESCE($2, sync_enabled),
               publish_new = COALESCE($3, publish_new),
               updated_at = now()
         WHERE artist_id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(artist_id)
    .bind(body.sync_enabled)
    .bind(body.publish_new)
    .execute(&state.pool)
    .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn disconnect(
    State(state): State<Arc<AppState>>,
    AuthedUser(user): AuthedUser,
) -> Result<StatusCode, ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;
    let res = sqlx::query(
        "UPDATE shop_sources SET deleted_at = now(), updated_at = now() WHERE artist_id = $1 AND deleted_at IS NULL",
    )
    .bind(artist_id)
    .execute(&state.pool)
    .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

// ─────────────────────────────────────────────────────────────────────────────
// POST /v1/studio/shop/publish
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
pub struct PublishResponse {
    pub published: u64,
}

/// Publish every imported draft that has an image. Works without an
/// image stay drafts (a work can't be shown without one).
pub async fn publish(
    State(state): State<Arc<AppState>>,
    AuthedUser(user): AuthedUser,
) -> Result<Json<PublishResponse>, ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;
    let res = sqlx::query(
        r#"
        UPDATE artworks a
           SET status = 'published',
               published_at = COALESCE(a.published_at, now()),
               updated_at = now()
          FROM shop_sources s
         WHERE s.artist_id = $1 AND s.deleted_at IS NULL
           AND a.shop_source_id = s.id
           AND a.artist_id = $1
           AND a.status = 'draft'
           AND a.deleted_at IS NULL
           AND a.removed_by_admin_at IS NULL
           AND EXISTS (SELECT 1 FROM artwork_images ai WHERE ai.artwork_id = a.id AND ai.is_primary)
        "#,
    )
    .bind(artist_id)
    .execute(&state.pool)
    .await?;
    Ok(Json(PublishResponse {
        published: res.rows_affected(),
    }))
}
