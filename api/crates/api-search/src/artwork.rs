//! `/v1/artworks/:id` and `/v1/artworks/:id/similar`.

use crate::extractors::AuthedUser;
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    Json,
};
use chrono::{DateTime, Utc};
use ml_art_core::db::Pool;
use ml_art_core::{
    auth::OptionalAnonId,
    error::ApiError,
    events::{self, EventName},
    images::url_for_s3_key,
    models::{ArtworkArtist, ArtworkFull, ArtworkImage, ArtworkSummary, Paginated},
};
use serde::Deserialize;
use sqlx::{postgres::PgArguments, Arguments, FromRow};
use std::sync::Arc;
use uuid::Uuid;

const SIMILAR_LIMIT_DEFAULT: i64 = 8;
const SIMILAR_LIMIT_MAX: i64 = 24;

// ─────────────────────────────────────────────────────────────────────────────
// GET /v1/artworks/:id
// ─────────────────────────────────────────────────────────────────────────────

pub async fn detail(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    // T-083 — admins bypass the `status='published'` +
    // `ar.status='active'` filters so they can preview drafts and
    // artworks by non-active artists inline. Non-admin callers see
    // exactly what they'd see today.
    auth: Option<AuthedUser>,
    OptionalAnonId(anon_id): OptionalAnonId,
    headers: HeaderMap,
) -> Result<Json<ArtworkFull>, ApiError> {
    let is_admin = auth.as_ref().is_some_and(|AuthedUser(u)| u.is_admin);
    let scope = if is_admin {
        DetailScope::Admin
    } else {
        DetailScope::Public
    };
    let full = load_artwork_full(&state.pool, id, scope)
        .await?
        .ok_or(ApiError::NotFound)?;

    // T-050 — artwork_viewed. Best-effort enqueue; never blocks the response.
    events::emit(
        &state.jobs,
        events::event_log(
            EventName::ArtworkViewed,
            anon_id,
            None,
            serde_json::json!({ "artwork_id": id }),
            events::extract_request_context(&headers),
        ),
    )
    .await;

    Ok(Json(full))
}

/// Who is asking for an artwork's detail, which decides what they may see.
pub(crate) enum DetailScope<'a> {
    /// Published work by an active artist.
    Public,
    /// T-083 — anything not deleted, so admins can check drafts inline.
    Admin,
    /// T-086 — a private preview link: only this draft artist's work, in
    /// the statuses the preview page itself lists.
    Preview {
        artist_id: Uuid,
        statuses: &'a [&'a str],
    },
}

/// Load one artwork as `ArtworkFull`, or `None` when it doesn't exist or
/// the scope can't see it. Images are limited to moderation-approved ones.
pub(crate) async fn load_artwork_full(
    pool: &Pool,
    id: Uuid,
    scope: DetailScope<'_>,
) -> Result<Option<ArtworkFull>, ApiError> {
    let scope_clause = match scope {
        DetailScope::Public => "AND a.status = 'published' AND ar.status = 'active'",
        DetailScope::Admin => "",
        DetailScope::Preview { .. } => "AND a.artist_id = $2 AND a.status = ANY($3)",
    };
    let sql = format!(
        r#"
        SELECT
            a.id, a.title, a.description, a.year_created,
            a.medium, a.medium_category, a.dimensions,
            a.price_cents, a.currency, a.availability,
            a.external_url, a.published_at,
            ar.id AS artist_id, ar.slug AS artist_slug,
            ar.display_name AS artist_name, ar.location AS artist_location,
            a.edition_size, a.made_with_ai, a.creator_name,
            CASE WHEN a.edition_size IS NULL THEN NULL ELSE GREATEST(
                a.edition_size - a.editions_sold_offline
                - (SELECT count(*) FROM orders o
                   WHERE o.artwork_id = a.id
                     AND o.status IN ('paid', 'shipped', 'delivered', 'disputed')),
                0)
            END AS editions_remaining,
            (a.availability = 'available'
             AND a.price_gbp_cents IS NOT NULL
             AND a.dimensions IS NOT NULL
             AND a.weight_grams IS NOT NULL
             AND a.ships_from_country IS NOT NULL
             AND ar.stripe_charges_enabled) AS purchasable
        FROM artworks a
        JOIN artists ar ON ar.id = a.artist_id
        WHERE a.id = $1
          AND a.deleted_at IS NULL
          AND ar.deleted_at IS NULL
          {scope_clause}
        "#
    );
    let mut args = PgArguments::default();
    args.add(id)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("{e}")))?;
    if let DetailScope::Preview {
        artist_id,
        statuses,
    } = scope
    {
        args.add(artist_id)
            .map_err(|e| ApiError::Internal(anyhow::anyhow!("{e}")))?;
        args.add(statuses.to_vec())
            .map_err(|e| ApiError::Internal(anyhow::anyhow!("{e}")))?;
    }
    let row: Option<ArtworkRow> =
        sqlx::query_as_with::<_, ArtworkRow, _>(sqlx::AssertSqlSafe(sql), args)
            .fetch_optional(pool)
            .await?;
    let Some(row) = row else {
        return Ok(None);
    };

    // Images for this artwork, ordered for display.
    let images: Vec<ImageRow> = sqlx::query_as(
        r#"
        SELECT id, s3_key, width, height, is_primary, display_order
        FROM artwork_images
        WHERE artwork_id = $1
          AND moderation_status = 'approved'
        ORDER BY is_primary DESC, display_order ASC
        "#,
    )
    .bind(id)
    .fetch_all(pool)
    .await?;

    Ok(Some(row.into_full(images)))
}

// ─────────────────────────────────────────────────────────────────────────────
// GET /v1/artworks/:id/similar
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize, Default)]
pub struct SimilarParams {
    #[serde(default)]
    limit: Option<i64>,
    #[serde(default)]
    include_same_artist: Option<bool>,
}

pub async fn similar(
    State(state): State<Arc<AppState>>,
    Path(id): Path<Uuid>,
    Query(params): Query<SimilarParams>,
) -> Result<Json<Paginated<ArtworkSummary>>, ApiError> {
    let limit = params
        .limit
        .unwrap_or(SIMILAR_LIMIT_DEFAULT)
        .clamp(1, SIMILAR_LIMIT_MAX);
    let include_same_artist = params.include_same_artist.unwrap_or(false);

    // Use the embedding of the anchor artwork as the query vector.
    // pgvector's `<=>` operator is cosine distance; we order ascending.
    let same_artist_clause = if include_same_artist {
        ""
    } else {
        "AND a.artist_id != anchor.artist_id"
    };

    let sql = format!(
        r#"
        WITH anchor AS (
            SELECT a.id AS artwork_id, a.artist_id, ae.embedding
            FROM artworks a
            JOIN artwork_embeddings ae ON ae.artwork_id = a.id
            WHERE a.id = $1
              AND ae.model_name = $2
              AND ae.model_version = $3
        )
        SELECT
            a.id,
            a.title,
            ar.id           AS artist_id,
            ar.display_name AS artist_name,
            ar.slug         AS artist_slug,
            a.creator_name,
            ai.s3_key       AS primary_s3_key,
            a.price_cents,
            a.currency,
            a.availability
        FROM anchor, artwork_embeddings ae
        JOIN artworks a  ON a.id = ae.artwork_id
        JOIN artists ar  ON ar.id = a.artist_id
        LEFT JOIN artwork_images ai
               ON ai.artwork_id = a.id
              AND ai.is_primary
              AND ai.moderation_status = 'approved'
        WHERE ae.model_name = $2
          AND ae.model_version = $3
          AND a.deleted_at IS NULL
          AND a.status = 'published'
          AND ar.deleted_at IS NULL
          AND ar.status = 'active'
          AND a.id != anchor.artwork_id
          {same_artist_clause}
        ORDER BY ae.embedding <=> anchor.embedding
        LIMIT $4
        "#
    );

    let rows: Vec<SimilarRow> =
        sqlx::query_as_with::<_, SimilarRow, _>(sqlx::AssertSqlSafe(sql), {
            let mut a = sqlx::postgres::PgArguments::default();
            a.add(id)
                .map_err(|e| ApiError::Internal(anyhow::anyhow!("{e}")))?;
            a.add(state.cfg.embedding_model_name.clone())
                .map_err(|e| ApiError::Internal(anyhow::anyhow!("{e}")))?;
            a.add(state.cfg.embedding_model_version.clone())
                .map_err(|e| ApiError::Internal(anyhow::anyhow!("{e}")))?;
            a.add(limit)
                .map_err(|e| ApiError::Internal(anyhow::anyhow!("{e}")))?;
            a
        })
        .fetch_all(&state.pool)
        .await?;

    let items: Vec<ArtworkSummary> = rows.into_iter().map(SimilarRow::into_summary).collect();

    Ok(Json(Paginated {
        items,
        next_cursor: None,
    }))
}

// ─────────────────────────────────────────────────────────────────────────────
// Row types
// ─────────────────────────────────────────────────────────────────────────────

#[derive(FromRow)]
struct ArtworkRow {
    id: Uuid,
    title: Option<String>,
    description: Option<String>,
    year_created: Option<i32>,
    medium: Option<String>,
    medium_category: Option<String>,
    dimensions: Option<serde_json::Value>,
    price_cents: Option<i64>,
    currency: String,
    availability: String,
    external_url: Option<String>,
    published_at: Option<DateTime<Utc>>,
    purchasable: bool,
    edition_size: Option<i32>,
    editions_remaining: Option<i64>,
    made_with_ai: bool,
    creator_name: Option<String>,
    artist_id: Uuid,
    artist_slug: String,
    artist_name: String,
    artist_location: Option<String>,
}

impl ArtworkRow {
    fn into_full(self, images: Vec<ImageRow>) -> ArtworkFull {
        ArtworkFull {
            id: self.id,
            title: self.title,
            description: self.description,
            year_created: self.year_created,
            medium: self.medium,
            medium_category: self.medium_category,
            dimensions: self.dimensions,
            price_cents: self.price_cents,
            currency: self.currency,
            availability: self.availability,
            external_url: self.external_url,
            published_at: self.published_at,
            purchasable: self.purchasable,
            edition_size: self.edition_size,
            made_with_ai: self.made_with_ai,
            creator_name: self.creator_name,
            editions_remaining: self.editions_remaining,
            artist: ArtworkArtist {
                id: self.artist_id,
                slug: self.artist_slug,
                display_name: self.artist_name,
                location: self.artist_location,
            },
            images: images.into_iter().map(ImageRow::into_image).collect(),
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
}

impl ImageRow {
    fn into_image(self) -> ArtworkImage {
        ArtworkImage {
            id: self.id,
            url: url_for_s3_key(&self.s3_key),
            width: self.width,
            height: self.height,
            is_primary: self.is_primary,
            display_order: self.display_order,
        }
    }
}

#[derive(FromRow)]
struct SimilarRow {
    id: Uuid,
    title: Option<String>,
    artist_id: Uuid,
    artist_name: String,
    artist_slug: String,
    /// T-095 — artist credit on a gallery's listing.
    #[sqlx(default)]
    creator_name: Option<String>,
    primary_s3_key: Option<String>,
    price_cents: Option<i64>,
    currency: String,
    availability: String,
}

impl SimilarRow {
    fn into_summary(self) -> ArtworkSummary {
        ArtworkSummary {
            id: self.id,
            title: self.title,
            artist_id: self.artist_id,
            artist_name: self.artist_name,
            artist_slug: self.artist_slug,
            creator_name: self.creator_name,
            primary_image_url: self.primary_s3_key.map(|k| url_for_s3_key(&k)),
            price_cents: self.price_cents,
            currency: self.currency,
            availability: self.availability,
        }
    }
}
