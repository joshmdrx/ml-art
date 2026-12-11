//! `/v1/studio/creators` — the artists a gallery page credits, and the
//! order its owner wants them shown in (T-096).
//!
//! A gallery page's works carry `artworks.creator_name`; the public page
//! turns those into filter buttons. `GET` lists every credited artist with
//! a work count, in the page's current order. `PUT /order` saves a new
//! order to `artists.creator_order`. Artists left out of the saved list
//! follow, most works first, so newly imported artists still show up.
//!
//! Resolves the page through `current_artist_id`, so an admin editing an
//! unclaimed draft orders the draft's artists (T-086).

use axum::{extract::State, Json};
use ml_art_core::{error::ApiError, models::CreatorCount};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

use crate::extractors::AuthedUser;
use crate::studio::current_artist_id;
use crate::AppState;

const MAX_NAMES: usize = 1000;

#[derive(Debug, Serialize)]
pub struct CreatorsResponse {
    pub items: Vec<CreatorCount>,
}

#[derive(Debug, Deserialize)]
pub struct OrderBody {
    pub names: Vec<String>,
}

/// Every artist credited on the page's works (any status but deleted),
/// in display order.
async fn load(pool: &sqlx::PgPool, artist_id: Uuid) -> Result<Vec<CreatorCount>, ApiError> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        r#"
        SELECT a.creator_name, count(*)
          FROM artworks a
          JOIN artists ar ON ar.id = a.artist_id
         WHERE a.artist_id = $1 AND a.deleted_at IS NULL
           AND a.creator_name IS NOT NULL
         GROUP BY a.creator_name, ar.creator_order
         ORDER BY array_position(ar.creator_order, a.creator_name) NULLS LAST,
                  count(*) DESC, a.creator_name
        "#,
    )
    .bind(artist_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(name, count)| CreatorCount { name, count })
        .collect())
}

// GET /v1/studio/creators
pub async fn list(
    State(state): State<Arc<AppState>>,
    AuthedUser(user): AuthedUser,
) -> Result<Json<CreatorsResponse>, ApiError> {
    let artist_id = current_artist_id(&state.pool, &user).await?;
    Ok(Json(CreatorsResponse {
        items: load(&state.pool, artist_id).await?,
    }))
}

// PUT /v1/studio/creators/order
pub async fn set_order(
    State(state): State<Arc<AppState>>,
    AuthedUser(user): AuthedUser,
    Json(body): Json<OrderBody>,
) -> Result<Json<CreatorsResponse>, ApiError> {
    if body.names.len() > MAX_NAMES {
        return Err(ApiError::BadRequest(format!(
            "at most {MAX_NAMES} artists can be ordered"
        )));
    }
    let artist_id = current_artist_id(&state.pool, &user).await?;
    // Keep only names the page actually credits, first occurrence wins.
    // Stale names would do no harm, but they'd pile up as credits change.
    let mut seen = std::collections::HashSet::new();
    let names: Vec<&str> = body
        .names
        .iter()
        .map(|n| n.as_str())
        .filter(|n| seen.insert(*n))
        .collect();
    sqlx::query(
        r#"
        UPDATE artists SET
            creator_order = ARRAY(
                SELECT n FROM unnest($2::text[]) WITH ORDINALITY AS t(n, i)
                 WHERE EXISTS (
                     SELECT 1 FROM artworks a
                      WHERE a.artist_id = $1 AND a.deleted_at IS NULL
                        AND a.creator_name = t.n
                 )
                 ORDER BY i
            ),
            updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(artist_id)
    .bind(&names)
    .execute(&state.pool)
    .await?;
    Ok(Json(CreatorsResponse {
        items: load(&state.pool, artist_id).await?,
    }))
}
