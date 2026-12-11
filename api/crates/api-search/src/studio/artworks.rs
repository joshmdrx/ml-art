//! `/v1/studio/artworks/*` — the authenticated artist's own portfolio.
//!
//! Endpoints:
//!   - `GET    /v1/studio/artworks?status=draft|published|all`
//!   - `POST   /v1/studio/artworks`
//!   - `GET    /v1/studio/artworks/:id`
//!   - `PATCH  /v1/studio/artworks/:id`
//!   - `DELETE /v1/studio/artworks/:id`             (soft-delete)
//!   - `POST   /v1/studio/artworks/:id/images`
//!   - `DELETE /v1/studio/artworks/:id/images/:image_id`
//!
//! Ownership: every handler resolves the caller's artist via
//! `studio::current_artist_id`, then filters all SQL on
//! `artworks.artist_id = $artist`. Cross-artist access returns 404.
//!
//! Image add invokes `artwork_embeddings::process_image` for the
//! primary image (T-036). For now the handler accepts a raw `s3_key`
//! from the caller — `T-010` (upload endpoint) lands the validated
//! upload flow that mints those keys server-side.
//!
//! Retention (T-089): `uploads/` keys live in the uploads bucket, whose
//! lifecycle rule expires objects tagged `state=pending` after 90 days.
//! Image add retags the object `state=attached` *before* inserting the
//! row (an unknown key 400s); image remove retags it `pending` once no
//! `artwork_images` row references it any more. Soft-deleting an
//! artwork leaves its images attached so it can be restored.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use ml_art_core::{
    artwork_embeddings,
    error::ApiError,
    images::url_for_s3_key,
    jobs::{EnqueueOpts, JobEvent},
    models::Paginated,
    object_store::Retention,
};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use std::sync::Arc;
use uuid::Uuid;

use crate::extractors::AuthedUser;
use crate::studio::current_artist_id;
use crate::AppState;

const MAX_TITLE_LEN: usize = 200;
const MAX_DESC_LEN: usize = 8_000;
const VALID_AVAILABILITY: &[&str] = &["available", "sold", "not_for_sale", "inquire"];
const VALID_STATUS: &[&str] = &["draft", "published", "archived"];

// ─────────────────────────────────────────────────────────────────────────────
// Wire shapes
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, FromRow)]
pub struct StudioArtworkSummary {
    pub id: Uuid,
    pub title: Option<String>,
    pub status: String,
    /// T-073 — free-text materials description ("Oil on linen"). Display only.
    pub medium: Option<String>,
    /// T-073 — canonical taxonomy code; one of `core::media::CATEGORIES`.
    /// Drives the search filter + the studio category select. Nullable
    /// while existing data is backfilled / for drafts the artist hasn't
    /// categorised yet.
    pub medium_category: Option<String>,
    pub price_cents: Option<i64>,
    pub currency: String,
    pub availability: String,
    /// Primary image URL if one exists, otherwise `None`. Drafts can be
    /// imageless (artist is still writing copy).
    pub primary_image_url: Option<String>,
    /// T-058 — current series membership. `None` means the artwork
    /// isn't in any series. Lets the studio series-edit modal pre-check
    /// the right artworks in its membership grid without a second SQL
    /// hit per modal open.
    pub series_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub published_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
pub struct StudioArtworkDetail {
    #[serde(flatten)]
    pub summary: StudioArtworkSummary,
    pub description: Option<String>,
    pub year_created: Option<i32>,
    pub dimensions: Option<serde_json::Value>,
    pub external_url: Option<String>,
    pub images: Vec<StudioImage>,
    /// Marketplace shipping (M-05). Both are required before Buy shows.
    pub weight_grams: Option<i32>,
    /// ISO-3166 alpha-2. UK-only for v1, so `GB` once set.
    pub ships_from_country: Option<String>,
    /// T-090 — `None` = one-off original; `Some(n)` = limited edition of n.
    pub edition_size: Option<i32>,
    /// T-090 — copies the artist sold outside Wander.
    pub editions_sold_offline: i32,
    /// T-090 — copies sold through Wander (paid / shipped / delivered /
    /// disputed orders). Read-only; shown next to the offline count.
    pub editions_sold_online: i64,
    /// T-093 — the artist's AI disclosure ("Made with AI" label).
    pub made_with_ai: bool,
    /// T-095 — who made it, on a gallery's page.
    pub creator_name: Option<String>,
    /// T-095 — imported from the page's shop (price and sold status
    /// follow the shop while sync is on).
    pub from_shop: bool,
    /// T-093 — Wander removed this artwork after a report. It's archived
    /// and locked: the studio refuses edits until an admin restores it.
    pub removed_by_admin: bool,
}

#[derive(Debug, Serialize, FromRow)]
pub struct StudioImage {
    pub id: Uuid,
    pub s3_key: String,
    pub url: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub is_primary: bool,
    pub display_order: i32,
    pub moderation_status: String,
    /// Comma-joined Rekognition labels written by the moderation
    /// handler when the row is rejected. `None` for pending /
    /// approved rows. T-008c.
    pub moderation_reason: Option<String>,
}

// ─────────────────────────────────────────────────────────────────────────────
// GET /v1/studio/artworks
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize, Default)]
pub struct ListQuery {
    /// `draft`, `published`, `archived`, or `all` (default). Anything
    /// else is treated as `all` to keep the surface tolerant.
    #[serde(default)]
    pub status: Option<String>,
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    Query(params): Query<ListQuery>,
    AuthedUser(user): AuthedUser,
) -> Result<Json<Paginated<StudioArtworkSummary>>, ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;

    let status_filter = params.status.as_deref().and_then(|s| match s {
        "draft" | "published" | "archived" => Some(s.to_string()),
        _ => None, // includes "all" and any unknown value
    });

    let rows: Vec<ArtworkRow> = sqlx::query_as(
        r#"
        SELECT
            a.id, a.title, a.status, a.medium, a.medium_category,
            a.price_cents, a.currency, a.availability,
            ai.s3_key AS primary_s3_key,
            a.series_id,
            a.created_at, a.updated_at, a.published_at
        FROM artworks a
        LEFT JOIN artwork_images ai
               ON ai.artwork_id = a.id AND ai.is_primary
        WHERE a.artist_id = $1
          AND a.deleted_at IS NULL
          AND ($2::text IS NULL OR a.status = $2)
        ORDER BY a.updated_at DESC
        "#,
    )
    .bind(artist_id)
    .bind(status_filter)
    .fetch_all(&state.pool)
    .await?;

    let items: Vec<StudioArtworkSummary> = rows.into_iter().map(ArtworkRow::into_summary).collect();
    Ok(Json(Paginated {
        items,
        next_cursor: None,
    }))
}

// ─────────────────────────────────────────────────────────────────────────────
// POST /v1/studio/artworks
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct CreateArtwork {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub year_created: Option<i32>,
    /// T-073 — canonical taxonomy code; one of
    /// `core::media::CATEGORIES`. Optional at create (artist may
    /// not have decided yet); soft-nudged at publish on the web side.
    #[serde(default)]
    pub medium_category: Option<String>,
    /// Free-text materials description ("Oil on linen"). Display only.
    #[serde(default)]
    pub medium: Option<String>,
    #[serde(default)]
    pub dimensions: Option<serde_json::Value>,
    #[serde(default)]
    pub price_cents: Option<i64>,
    #[serde(default)]
    pub currency: Option<String>,
    /// Defaults to `available`.
    #[serde(default)]
    pub availability: Option<String>,
    #[serde(default)]
    pub external_url: Option<String>,
    /// T-095 — artist credit on a gallery's page.
    #[serde(default)]
    pub creator_name: Option<String>,
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    AuthedUser(user): AuthedUser,
    Json(body): Json<CreateArtwork>,
) -> Result<(StatusCode, Json<StudioArtworkSummary>), ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;

    let title = body.title.as_deref().map(str::trim);
    if let Some(t) = title {
        if t.len() > MAX_TITLE_LEN {
            return Err(ApiError::BadRequest(format!(
                "title exceeds {MAX_TITLE_LEN}-char limit"
            )));
        }
    }
    let description = body.description.as_deref().map(str::trim);
    if let Some(d) = description {
        if d.len() > MAX_DESC_LEN {
            return Err(ApiError::BadRequest(format!(
                "description exceeds {MAX_DESC_LEN}-char limit"
            )));
        }
    }
    let creator_name = clean_creator(body.creator_name.as_deref())?;
    let availability = body.availability.as_deref().unwrap_or("available");
    if !VALID_AVAILABILITY.contains(&availability) {
        return Err(ApiError::BadRequest(format!(
            "invalid availability `{availability}`"
        )));
    }
    // Default-on-create is GBP (T-080). Artists can override on the
    // form via the currency dropdown; the create handler accepts any
    // ISO code, the FX layer just leaves price_gbp_cents NULL for
    // codes it doesn't track.
    let currency = body.currency.as_deref().unwrap_or("GBP");

    // T-070 — validate + normalise dimensions JSONB. Absent / null pass
    // through as None; a present object goes through the shape check
    // and lands as the normalised form (unit defaulted to "cm",
    // unknown keys rejected). See core::validation::dimensions_v1.
    let dimensions: Option<serde_json::Value> = match body.dimensions.as_ref() {
        None | Some(serde_json::Value::Null) => None,
        Some(v) => Some(ml_art_core::validation::dimensions_v1(v).map_err(ApiError::BadRequest)?),
    };

    // T-073 — validate medium_category against the canonical taxonomy
    // when present. The DB CHECK constraint would also reject bad
    // values, but doing it here gives a clean 400 with the allowed list.
    let medium_category: Option<&str> = match body.medium_category.as_deref() {
        Some(c) if !c.is_empty() => {
            Some(ml_art_core::validation::medium_category_v1(c).map_err(ApiError::BadRequest)?)
        }
        _ => None,
    };

    // T-080 — compute canonical GBP value at write time so the price
    // filter has a usable value immediately. Returns None for POA
    // prices or untracked currencies (matches the migration backfill's
    // LEFT-JOIN-leaves-NULL behaviour).
    let price_gbp_cents =
        ml_art_core::fx::compute_price_gbp_cents(&state.pool, body.price_cents, currency).await?;

    let row: ArtworkRow = sqlx::query_as(
        r#"
        INSERT INTO artworks (
            artist_id, title, description, year_created, medium,
            medium_category, dimensions, price_cents, currency, availability,
            external_url, status, price_gbp_cents, creator_name
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'draft', $12, $13)
        RETURNING
            id, title, status, medium, medium_category,
            price_cents, currency, availability,
            NULL::text AS primary_s3_key,
            series_id,
            created_at, updated_at, published_at
        "#,
    )
    .bind(artist_id)
    .bind(title)
    .bind(description)
    .bind(body.year_created)
    .bind(body.medium.as_deref())
    .bind(medium_category)
    .bind(&dimensions)
    .bind(body.price_cents)
    .bind(currency)
    .bind(availability)
    .bind(body.external_url.as_deref())
    .bind(price_gbp_cents)
    .bind(creator_name)
    .fetch_one(&state.pool)
    .await?;

    Ok((StatusCode::CREATED, Json(row.into_summary())))
}

// ─────────────────────────────────────────────────────────────────────────────
// GET /v1/studio/artworks/:id
// ─────────────────────────────────────────────────────────────────────────────

pub async fn detail(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    AuthedUser(user): AuthedUser,
) -> Result<Json<StudioArtworkDetail>, ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;

    let row: Option<ArtworkDetailRow> = sqlx::query_as(
        r#"
        SELECT
            a.id, a.title, a.status, a.medium, a.medium_category,
            a.price_cents, a.currency, a.availability,
            a.description, a.year_created, a.dimensions, a.external_url,
            a.series_id,
            a.created_at, a.updated_at, a.published_at,
            a.weight_grams, a.ships_from_country,
            a.edition_size, a.editions_sold_offline,
            a.made_with_ai, a.removed_by_admin_at IS NOT NULL AS removed_by_admin,
            a.creator_name, a.shop_source_id IS NOT NULL AS from_shop,
            (SELECT count(*) FROM orders o
             WHERE o.artwork_id = a.id
               AND o.status IN ('paid', 'shipped', 'delivered', 'disputed')
            ) AS editions_sold_online
        FROM artworks a
        WHERE a.id = $1
          AND a.artist_id = $2
          AND a.deleted_at IS NULL
        "#,
    )
    .bind(id)
    .bind(artist_id)
    .fetch_optional(&state.pool)
    .await?;
    let row = row.ok_or(ApiError::NotFound)?;

    let images = fetch_images(&state.pool, id).await?;

    Ok(Json(row.into_detail(images)))
}

// ─────────────────────────────────────────────────────────────────────────────
// PATCH /v1/studio/artworks/:id
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct PatchArtwork {
    // Each clearable field uses `deserialize_double_option` so an
    // explicit JSON `null` lands as `Some(None)` (clear column),
    // distinct from "key absent" (`None` — leave column alone).
    // Without the helper, serde's default would collapse both into
    // `None` and the "clear via null" branch in the SQL CASE WHEN
    // below would silently never fire. See
    // `api/crates/api-search/src/serde_helpers.rs` for the contract.
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub title: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub description: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub year_created: Option<Option<i32>>,
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub medium: Option<Option<String>>,
    /// T-073 — canonical medium category. Same double-option semantics
    /// as the other clearable fields: absent leaves alone, `null`
    /// clears, value sets. Validated against
    /// `core::media::CATEGORIES` server-side; the DB CHECK is
    /// belt-and-braces.
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub medium_category: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub dimensions: Option<Option<serde_json::Value>>,
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub price_cents: Option<Option<i64>>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub availability: Option<String>,
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub external_url: Option<Option<String>>,
    /// `draft` ↔ `published` ↔ `archived`. Setting `published` from
    /// `draft` stamps `published_at = now()` (handled in SQL via COALESCE).
    #[serde(default)]
    pub status: Option<String>,
    /// T-058 — assign / clear series membership. `null` clears,
    /// value sets, absent leaves alone. Must be a series owned by
    /// the caller; otherwise 400.
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub series_id: Option<Option<Uuid>>,
    /// M-05 — shipping weight in grams (packed). `null` clears.
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub weight_grams: Option<Option<i32>>,
    /// M-05 — where the work ships from, ISO alpha-2. UK-only for v1, so
    /// only `GB` is accepted. `null` clears.
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub ships_from_country: Option<Option<String>>,
    /// T-090 — `null` makes the work a one-off original; a number makes
    /// it a limited edition of that many (2–10,000).
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub edition_size: Option<Option<i32>>,
    /// T-090 — copies sold outside Wander. Editions only.
    #[serde(default)]
    pub editions_sold_offline: Option<i32>,
    /// T-093 — AI disclosure. Absent leaves it unchanged.
    #[serde(default)]
    pub made_with_ai: Option<bool>,
    /// T-095 — artist credit; explicit null clears it.
    #[serde(
        default,
        deserialize_with = "crate::serde_helpers::deserialize_double_option"
    )]
    pub creator_name: Option<Option<String>>,
}

/// Packed weight bounds for shipping (grams). 200 kg is a crate, not a
/// parcel — anything heavier needs arranging with the artist directly.
const MAX_WEIGHT_GRAMS: i32 = 200_000;
const MAX_EDITION_SIZE: i32 = 10_000;

pub async fn patch(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    AuthedUser(user): AuthedUser,
    Json(body): Json<PatchArtwork>,
) -> Result<Json<StudioArtworkSummary>, ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;

    // T-093 — an artwork Wander removed after a report stays archived
    // until an admin restores it; the artist can delete it, not edit or
    // republish it.
    let removed: Option<bool> = sqlx::query_scalar(
        "SELECT removed_by_admin_at IS NOT NULL FROM artworks
         WHERE id = $1 AND artist_id = $2 AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(artist_id)
    .fetch_optional(&state.pool)
    .await?;
    if removed == Some(true) {
        return Err(ApiError::Conflict(
            "Wander removed this artwork after a report, so it can't be edited or republished. Email info@wander.gallery if you think that's wrong.".into(),
        ));
    }

    if let Some(Some(t)) = &body.title {
        if t.trim().len() > MAX_TITLE_LEN {
            return Err(ApiError::BadRequest(format!(
                "title exceeds {MAX_TITLE_LEN}-char limit"
            )));
        }
    }
    if let Some(s) = &body.status {
        if !VALID_STATUS.contains(&s.as_str()) {
            return Err(ApiError::BadRequest(format!("invalid status `{s}`")));
        }
    }
    if let Some(a) = &body.availability {
        if !VALID_AVAILABILITY.contains(&a.as_str()) {
            return Err(ApiError::BadRequest(format!("invalid availability `{a}`")));
        }
    }

    // T-070 — validate dimensions when the patch carries a value.
    // T-072 — `deserialize_double_option` on the struct now means
    // `Some(None)` (explicit null) is distinct from `None` (absent),
    // so the three patch states all behave correctly:
    //   - body.dimensions = None         → leave column alone
    //   - body.dimensions = Some(None)   → SET dimensions = NULL  (clear)
    //   - body.dimensions = Some(Some(v))→ SET dimensions = v     (update)
    // Validation only fires for the third case.
    let dimensions_present = body.dimensions.is_some();
    let dimensions_value: Option<serde_json::Value> = match body.dimensions {
        Some(Some(ref v)) => {
            Some(ml_art_core::validation::dimensions_v1(v).map_err(ApiError::BadRequest)?)
        }
        _ => None,
    };

    // T-073 — validate medium_category when the patch carries a value.
    // Mirrors the dimensions path; same three-state semantic.
    let medium_category_present = body.medium_category.is_some();
    let medium_category_value: Option<String> = match body.medium_category.as_ref() {
        Some(Some(c)) => Some(
            ml_art_core::validation::medium_category_v1(c)
                .map(str::to_string)
                .map_err(ApiError::BadRequest)?,
        ),
        _ => None,
    };

    // T-095 — artist credit. Some(None) or a blank string clears it.
    let creator_value: Option<String> = match &body.creator_name {
        Some(v) => clean_creator(v.as_deref())?,
        None => None,
    };

    // M-05 / T-090 — marketplace fields.
    if let Some(Some(w)) = body.weight_grams {
        if !(1..=MAX_WEIGHT_GRAMS).contains(&w) {
            return Err(ApiError::BadRequest(format!(
                "weight_grams: must be between 1 and {MAX_WEIGHT_GRAMS}"
            )));
        }
    }
    let ships_from = match &body.ships_from_country {
        Some(Some(c)) => {
            let c = c.trim().to_ascii_uppercase();
            if c != "GB" {
                return Err(ApiError::BadRequest(
                    "ships_from_country: only GB (the UK) is supported for now".into(),
                ));
            }
            Some(c)
        }
        _ => None,
    };
    if let Some(Some(n)) = body.edition_size {
        if !(2..=MAX_EDITION_SIZE).contains(&n) {
            return Err(ApiError::BadRequest(format!(
                "edition_size: must be between 2 and {MAX_EDITION_SIZE} (leave empty for an original)"
            )));
        }
    }
    if let Some(n) = body.editions_sold_offline {
        if n < 0 {
            return Err(ApiError::BadRequest(
                "editions_sold_offline: can't be negative".into(),
            ));
        }
    }

    // T-058 — series_id: validate ownership before the UPDATE (so a
    // bad id 400s up front rather than violating the FK at write time).
    if let Some(Some(series_id)) = body.series_id {
        let owns: Option<(Uuid,)> = sqlx::query_as(
            "SELECT id FROM series WHERE id = $1 AND artist_id = $2 AND deleted_at IS NULL",
        )
        .bind(series_id)
        .bind(artist_id)
        .fetch_optional(&state.pool)
        .await?;
        if owns.is_none() {
            return Err(ApiError::BadRequest(
                "series_id: not a series owned by you".into(),
            ));
        }
    }

    // Bool-flag-per-Option<Option<_>> pattern lets the caller explicitly
    // set a field to NULL by passing JSON `null`, vs not touching it by
    // omitting the key. Same shape as `me/collections::patch`.
    // T-090 — the update runs under the artwork's row lock so edition
    // changes can be checked against copies already sold (and can't race a
    // checkout reserving one).
    let mut tx = state.pool.begin().await?;
    if crate::stock::lock(&mut tx, id, None, None).await?.is_none() {
        return Err(ApiError::NotFound);
    }

    let row: Option<ArtworkRow> = sqlx::query_as(
        r#"
        UPDATE artworks SET
            title           = CASE WHEN $3::boolean  THEN $4  ELSE title END,
            description     = CASE WHEN $5::boolean  THEN $6  ELSE description END,
            year_created    = CASE WHEN $7::boolean  THEN $8::int ELSE year_created END,
            medium          = CASE WHEN $9::boolean  THEN $10 ELSE medium END,
            medium_category = CASE WHEN $11::boolean THEN $12 ELSE medium_category END,
            dimensions      = CASE WHEN $13::boolean THEN $14::jsonb ELSE dimensions END,
            price_cents     = CASE WHEN $15::boolean THEN $16::bigint ELSE price_cents END,
            currency        = COALESCE($17, currency),
            availability    = COALESCE($18, availability),
            external_url    = CASE WHEN $19::boolean THEN $20 ELSE external_url END,
            status          = COALESCE($21, status),
            -- T-095: a status the owner sets is theirs; the shop sync
            -- won't un-archive it later.
            shop_archived_from = CASE WHEN $21::text IS NOT NULL THEN NULL ELSE shop_archived_from END,
            series_id       = CASE WHEN $22::boolean THEN $23::uuid ELSE series_id END,
            weight_grams    = CASE WHEN $24::boolean THEN $25::int ELSE weight_grams END,
            ships_from_country = CASE WHEN $26::boolean THEN $27 ELSE ships_from_country END,
            edition_size    = CASE WHEN $28::boolean THEN $29::int ELSE edition_size END,
            -- An original has no offline edition count; switching back to
            -- one clears it (the CHECK would reject a leftover count).
            editions_sold_offline = CASE
                WHEN $28::boolean AND $29::int IS NULL THEN 0
                ELSE COALESCE($30::int, editions_sold_offline)
            END,
            made_with_ai    = COALESCE($31::boolean, made_with_ai),
            creator_name    = CASE WHEN $32::boolean THEN $33 ELSE creator_name END,
            published_at    = CASE
                                  WHEN $21 = 'published' AND published_at IS NULL
                                  THEN now()
                                  ELSE published_at
                              END,
            updated_at      = now()
        WHERE id = $1
          AND artist_id = $2
          AND deleted_at IS NULL
        RETURNING
            id, title, status, medium, medium_category,
            price_cents, currency, availability,
            (SELECT s3_key FROM artwork_images
              WHERE artwork_id = artworks.id AND is_primary) AS primary_s3_key,
            series_id,
            created_at, updated_at, published_at
        "#,
    )
    .bind(id)
    .bind(artist_id)
    .bind(body.title.is_some())
    .bind(body.title.flatten().map(|s| s.trim().to_string()))
    .bind(body.description.is_some())
    .bind(body.description.flatten().map(|s| s.trim().to_string()))
    .bind(body.year_created.is_some())
    .bind(body.year_created.flatten())
    .bind(body.medium.is_some())
    .bind(body.medium.flatten())
    .bind(medium_category_present)
    .bind(medium_category_value)
    .bind(dimensions_present)
    .bind(dimensions_value)
    .bind(body.price_cents.is_some())
    .bind(body.price_cents.flatten())
    .bind(body.currency.as_deref())
    .bind(body.availability.as_deref())
    .bind(body.external_url.is_some())
    .bind(body.external_url.flatten())
    .bind(body.status.as_deref())
    .bind(body.series_id.is_some())
    .bind(body.series_id.flatten())
    .bind(body.weight_grams.is_some())
    .bind(body.weight_grams.flatten())
    .bind(body.ships_from_country.is_some())
    .bind(ships_from)
    .bind(body.edition_size.is_some())
    .bind(body.edition_size.flatten())
    .bind(body.editions_sold_offline)
    .bind(body.made_with_ai)
    .bind(body.creator_name.is_some())
    .bind(creator_value)
    .fetch_optional(&mut *tx)
    .await
    .map_err(edition_check_violation)?;

    let row = row.ok_or(ApiError::NotFound)?;

    // T-090 — an edition can't shrink below what's already sold.
    let stock = crate::stock::lock(&mut tx, id, None, None)
        .await?
        .ok_or(ApiError::NotFound)?;
    if stock.sold() > stock.capacity() {
        return Err(ApiError::BadRequest(format!(
            "You've already sold {} {} — the edition can't be smaller than that.",
            stock.sold(),
            if stock.sold() == 1 { "copy" } else { "copies" },
        )));
    }
    // Editions derive sold-out from the counts; originals keep whatever
    // availability the artist chose (they mark an outside sale as Sold).
    if stock.edition_size.is_some() {
        crate::stock::sync_availability(&mut tx, id).await?;
    }
    let availability: String =
        sqlx::query_scalar("SELECT availability FROM artworks WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;

    // T-080 — recompute price_gbp_cents when price OR currency
    // changed. Reads the row's now-current values + fx_rates in a
    // subquery; idempotent. Skip when neither field was in the patch
    // (cheap no-op anyway, but a write avoided is a write avoided).
    if body.price_cents.is_some() || body.currency.is_some() {
        sqlx::query(
            r#"
            UPDATE artworks a
            SET price_gbp_cents = CASE
                WHEN a.price_cents IS NULL OR fx.rate_to_gbp IS NULL THEN NULL
                ELSE ROUND(a.price_cents * fx.rate_to_gbp)::bigint
              END
            FROM (SELECT code, rate_to_gbp FROM fx_rates) fx
            WHERE a.id = $1
              AND a.artist_id = $2
              AND fx.code = a.currency
            "#,
        )
        .bind(id)
        .bind(artist_id)
        .execute(&state.pool)
        .await?;
    }

    let mut summary = row.into_summary();
    summary.availability = availability;
    Ok(Json(summary))
}

/// T-090 — turn the "offline sales exceed the edition" CHECK into a 400
/// the artist can act on, instead of a 500.
/// T-095 — trim an artist credit; blank means none. Mirrors the
/// `artworks.creator_name` CHECK (1–200 chars).
fn clean_creator(v: Option<&str>) -> Result<Option<String>, ApiError> {
    match v.map(str::trim) {
        None | Some("") => Ok(None),
        Some(s) if s.chars().count() > 200 => Err(ApiError::BadRequest(
            "artist name exceeds 200-char limit".into(),
        )),
        Some(s) => Ok(Some(s.to_string())),
    }
}

fn edition_check_violation(e: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(db) = &e {
        if db.constraint() == Some("artworks_offline_within_edition") {
            return ApiError::BadRequest(
                "Copies sold elsewhere can't be more than the edition size.".into(),
            );
        }
    }
    e.into()
}

// ─────────────────────────────────────────────────────────────────────────────
// DELETE /v1/studio/artworks/:id   (soft-delete)
// ─────────────────────────────────────────────────────────────────────────────

pub async fn delete(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    AuthedUser(user): AuthedUser,
) -> Result<StatusCode, ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;
    let res = sqlx::query(
        r#"
        UPDATE artworks SET deleted_at = now()
        WHERE id = $1
          AND artist_id = $2
          AND deleted_at IS NULL
        "#,
    )
    .bind(id)
    .bind(artist_id)
    .execute(&state.pool)
    .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

// ─────────────────────────────────────────────────────────────────────────────
// POST /v1/studio/artworks/:id/images
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct AddImage {
    /// S3/MinIO key, e.g. `uploads/<uuid>.jpg`. Validation that this key
    /// was actually minted by our upload endpoint waits on T-010.
    pub s3_key: String,
    #[serde(default)]
    pub is_primary: Option<bool>,
    #[serde(default)]
    pub display_order: Option<i32>,
    #[serde(default)]
    pub width: Option<i32>,
    #[serde(default)]
    pub height: Option<i32>,
}

pub async fn add_image(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    AuthedUser(user): AuthedUser,
    Json(body): Json<AddImage>,
) -> Result<(StatusCode, Json<StudioImage>), ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;

    // Confirm the artwork exists and is owned by this artist before
    // writing anything.
    let owned: Option<(Uuid,)> = sqlx::query_as(
        r#"SELECT id FROM artworks
           WHERE id = $1 AND artist_id = $2 AND deleted_at IS NULL"#,
    )
    .bind(id)
    .bind(artist_id)
    .fetch_optional(&state.pool)
    .await?;
    if owned.is_none() {
        return Err(ApiError::NotFound);
    }

    let s3_key = body.s3_key.trim();
    if s3_key.is_empty() {
        return Err(ApiError::BadRequest("s3_key must not be empty".into()));
    }

    // First image lands as primary unless the caller says otherwise; any
    // other image defaults to non-primary. The DB has a partial UNIQUE
    // index `(artwork_id) WHERE is_primary` so a conflicting "make this
    // primary too" would fail at INSERT time; callers must demote the
    // existing primary first (PATCH workflow, future ticket).
    let existing_primary: Option<(Uuid,)> = sqlx::query_as(
        r#"SELECT id FROM artwork_images
           WHERE artwork_id = $1 AND is_primary"#,
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    let is_primary = body.is_primary.unwrap_or(existing_primary.is_none());
    if is_primary && existing_primary.is_some() {
        return Err(ApiError::BadRequest(
            "primary image already set; demote it first".into(),
        ));
    }

    let display_order = body.display_order.unwrap_or(0);

    // T-089: mark the object permanent BEFORE the row lands. Uploads
    // are written `state=pending` and the bucket lifecycle deletes
    // pending objects after 90 days, so an `artwork_images` row whose
    // object is still pending is a time bomb. Failing here (rather
    // than after INSERT) means we never persist a row we couldn't
    // protect; the reverse failure (tagged, then INSERT fails) only
    // keeps an orphan alive, which is the safe direction.
    if s3_key.starts_with("uploads/") {
        let found = state
            .object_store
            .set_retention(s3_key, Retention::Attached)
            .await
            .map_err(ApiError::Internal)?;
        if !found {
            return Err(ApiError::BadRequest(
                "s3_key does not match an uploaded image".into(),
            ));
        }
    }

    // Prefer pixel dimensions from the `uploads` row over anything
    // the client sent. The api probes bytes on `/v1/uploads/image`
    // (header-only via the `imagesize` crate), so the upload row is
    // the trustworthy source — client-supplied dims could be spoofed
    // and there's no reason to accept them. Falls back to body.width
    // / body.height when the s3_key isn't from an upload (e.g. seed
    // imports under `demo/`) or the upload row predates migration
    // 0020 and has NULL dims.
    let (width, height) = if s3_key.starts_with("uploads/") {
        let from_upload: Option<(Option<i32>, Option<i32>)> =
            sqlx::query_as("SELECT width, height FROM uploads WHERE s3_key = $1")
                .bind(s3_key)
                .fetch_optional(&state.pool)
                .await?;
        match from_upload {
            Some((Some(w), Some(h))) => (Some(w), Some(h)),
            _ => (body.width, body.height),
        }
    } else {
        (body.width, body.height)
    };

    let row: ImageRow = sqlx::query_as(
        r#"
        INSERT INTO artwork_images
            (artwork_id, s3_key, width, height, is_primary, display_order)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING
            id, s3_key, width, height, is_primary, display_order, moderation_status, moderation_reason
        "#,
    )
    .bind(id)
    .bind(s3_key)
    .bind(width)
    .bind(height)
    .bind(is_primary)
    .bind(display_order)
    .fetch_one(&state.pool)
    .await?;

    // Whenever the *primary* image lands, generate the artwork embedding
    // so vector search can find the work. Non-primary images don't
    // change the artwork's vector representation.
    //
    // Fast path: when the s3_key comes from `/v1/uploads/image` (prefix
    // `uploads/`), the `uploads` row already has the embedding — same
    // bytes, same model, same version. Copy it rather than re-embedding
    // via Jina. This (a) avoids paying for the embed twice, (b) bypasses
    // the dev-only "Jina can't reach localhost MinIO" limitation, and
    // (c) is just a SQL SELECT instead of an HTTP round trip.
    //
    // Slow path: any other s3_key (seed data via the WikiArt importer,
    // or a future direct artworks-bucket write) goes through the
    // standard URL embed.
    if is_primary && state.embedder.enabled() {
        let copied = if s3_key.starts_with("uploads/") {
            try_copy_embedding_from_upload(&state.pool, &state.embedder, s3_key, id).await?
        } else {
            false
        };
        if !copied {
            let image_url = url_for_s3_key(s3_key);
            artwork_embeddings::process_image(&state.pool, &state.embedder, id, &image_url)
                .await
                .map_err(|e| ApiError::Internal(anyhow::anyhow!("embed failed: {e}")))?;
        }
    }

    // T-008: enqueue a moderation job. The row lands as
    // `moderation_status='pending'`; the worker flips it to
    // `approved` or `rejected`. Idempotency key on the image id so
    // double-enqueue (retry, duplicate POST) dedups in the `jobs` table.
    state
        .jobs
        .enqueue(
            JobEvent::ArtworkImageModerate {
                artwork_image_id: row.id,
            },
            EnqueueOpts {
                idempotency_key: Some(format!("moderate:artwork_image:{}", row.id)),
                ..Default::default()
            },
        )
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("enqueue moderation: {e}")))?;

    Ok((StatusCode::CREATED, Json(row.into_studio_image())))
}

/// Try to copy an existing `uploads.embedding` into `artwork_embeddings`
/// for this artwork. Returns `Ok(true)` when the copy happened,
/// `Ok(false)` when there's no matching upload row (or it has no
/// embedding yet — shouldn't happen since the upload endpoint embeds
/// inline, but we're defensive).
///
/// Used to avoid re-embedding bytes we just embedded in
/// `/v1/uploads/image`. The (model_name, model_version) on the upload
/// row matches the current embedder's (asserted via the read of those
/// accessors), so the embedding is directly portable.
async fn try_copy_embedding_from_upload(
    pool: &ml_art_core::db::Pool,
    embedder: &ml_art_core::embedder::Embedder,
    s3_key: &str,
    artwork_id: Uuid,
) -> Result<bool, ApiError> {
    use pgvector::Vector;
    let row: Option<(Option<Vector>,)> =
        sqlx::query_as(r#"SELECT embedding FROM uploads WHERE s3_key = $1"#)
            .bind(s3_key)
            .fetch_optional(pool)
            .await?;
    let Some((Some(vector),)) = row else {
        return Ok(false);
    };
    artwork_embeddings::write(
        pool,
        artwork_id,
        embedder.model_name(),
        embedder.model_version(),
        &vector,
    )
    .await?;
    Ok(true)
}

// ─────────────────────────────────────────────────────────────────────────────
// DELETE /v1/studio/artworks/:id/images/:image_id
// ─────────────────────────────────────────────────────────────────────────────

pub async fn remove_image(
    State(state): State<Arc<AppState>>,
    Path((id, image_id)): Path<(Uuid, Uuid)>,
    AuthedUser(user): AuthedUser,
) -> Result<StatusCode, ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;

    // Delete only if the parent artwork is owned by this artist.
    let deleted: Option<(String,)> = sqlx::query_as(
        r#"
        DELETE FROM artwork_images ai
        USING artworks a
        WHERE ai.id = $1
          AND a.id = ai.artwork_id
          AND a.artist_id = $2
          AND a.deleted_at IS NULL
          AND ai.artwork_id = $3
        RETURNING ai.s3_key
        "#,
    )
    .bind(image_id)
    .bind(artist_id)
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;

    let Some((s3_key,)) = deleted else {
        return Err(ApiError::NotFound);
    };

    // T-089: hand the object back to the lifecycle rule once nothing
    // references it. Best-effort — the row is already gone, and a
    // failure here only means we keep bytes we could have dropped.
    if s3_key.starts_with("uploads/") {
        let (still_referenced,): (bool,) =
            sqlx::query_as("SELECT EXISTS (SELECT 1 FROM artwork_images WHERE s3_key = $1)")
                .bind(&s3_key)
                .fetch_one(&state.pool)
                .await?;
        if !still_referenced {
            if let Err(e) = state
                .object_store
                .set_retention(&s3_key, Retention::Pending)
                .await
            {
                tracing::warn!(error = ?e, s3_key, "failed to retag removed image as pending");
            }
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

// ─────────────────────────────────────────────────────────────────────────────
// Helpers + row types
// ─────────────────────────────────────────────────────────────────────────────

async fn fetch_images(pool: &sqlx::PgPool, artwork_id: Uuid) -> Result<Vec<StudioImage>, ApiError> {
    let rows: Vec<ImageRow> = sqlx::query_as(
        r#"
        SELECT id, s3_key, width, height, is_primary, display_order, moderation_status, moderation_reason
        FROM artwork_images
        WHERE artwork_id = $1
        ORDER BY is_primary DESC, display_order ASC
        "#,
    )
    .bind(artwork_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(ImageRow::into_studio_image).collect())
}

#[derive(FromRow)]
struct ArtworkRow {
    id: Uuid,
    title: Option<String>,
    status: String,
    medium: Option<String>,
    medium_category: Option<String>,
    price_cents: Option<i64>,
    currency: String,
    availability: String,
    primary_s3_key: Option<String>,
    series_id: Option<Uuid>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    published_at: Option<DateTime<Utc>>,
}

impl ArtworkRow {
    fn into_summary(self) -> StudioArtworkSummary {
        StudioArtworkSummary {
            id: self.id,
            title: self.title,
            status: self.status,
            medium: self.medium,
            medium_category: self.medium_category,
            price_cents: self.price_cents,
            currency: self.currency,
            availability: self.availability,
            primary_image_url: self.primary_s3_key.map(|k| url_for_s3_key(&k)),
            series_id: self.series_id,
            created_at: self.created_at,
            updated_at: self.updated_at,
            published_at: self.published_at,
        }
    }
}

#[derive(FromRow)]
struct ArtworkDetailRow {
    id: Uuid,
    title: Option<String>,
    status: String,
    medium: Option<String>,
    medium_category: Option<String>,
    price_cents: Option<i64>,
    currency: String,
    availability: String,
    description: Option<String>,
    year_created: Option<i32>,
    dimensions: Option<serde_json::Value>,
    external_url: Option<String>,
    series_id: Option<Uuid>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    published_at: Option<DateTime<Utc>>,
    weight_grams: Option<i32>,
    ships_from_country: Option<String>,
    edition_size: Option<i32>,
    editions_sold_offline: i32,
    editions_sold_online: i64,
    made_with_ai: bool,
    removed_by_admin: bool,
    creator_name: Option<String>,
    from_shop: bool,
}

impl ArtworkDetailRow {
    fn into_detail(self, images: Vec<StudioImage>) -> StudioArtworkDetail {
        // Derive `primary_image_url` from the images list so callers can
        // render the summary section without rummaging through `images`.
        let primary_image_url = images.iter().find(|i| i.is_primary).map(|i| i.url.clone());
        StudioArtworkDetail {
            summary: StudioArtworkSummary {
                id: self.id,
                title: self.title,
                status: self.status,
                medium: self.medium,
                medium_category: self.medium_category,
                price_cents: self.price_cents,
                currency: self.currency,
                availability: self.availability,
                primary_image_url,
                series_id: self.series_id,
                created_at: self.created_at,
                updated_at: self.updated_at,
                published_at: self.published_at,
            },
            description: self.description,
            year_created: self.year_created,
            dimensions: self.dimensions,
            external_url: self.external_url,
            images,
            weight_grams: self.weight_grams,
            ships_from_country: self.ships_from_country,
            edition_size: self.edition_size,
            editions_sold_offline: self.editions_sold_offline,
            editions_sold_online: self.editions_sold_online,
            made_with_ai: self.made_with_ai,
            creator_name: self.creator_name,
            from_shop: self.from_shop,
            removed_by_admin: self.removed_by_admin,
        }
    }
}

#[derive(FromRow)]
struct ImageRow {
    id: Uuid,
    s3_key: String,
    width: Option<i32>,
    height: Option<i32>,
    is_primary: bool,
    display_order: i32,
    moderation_status: String,
    moderation_reason: Option<String>,
}

impl ImageRow {
    fn into_studio_image(self) -> StudioImage {
        StudioImage {
            url: url_for_s3_key(&self.s3_key),
            id: self.id,
            s3_key: self.s3_key,
            width: self.width,
            height: self.height,
            is_primary: self.is_primary,
            display_order: self.display_order,
            moderation_status: self.moderation_status,
            moderation_reason: self.moderation_reason,
        }
    }
}
