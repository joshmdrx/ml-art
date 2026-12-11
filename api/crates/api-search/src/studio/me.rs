//! `GET /v1/studio/me` — the artist record for the authenticated caller.
//!
//! Returns 404 (intentionally — same shape as the rest of `/v1/studio/*`)
//! when the user has no `artists` row linked. Lets the web client tell
//! "signed-in non-artist" from "signed-in artist" without exposing
//! whether any *other* artist exists.

use axum::{extract::State, Json};
use chrono::{DateTime, Utc};
use ml_art_core::{
    error::ApiError,
    policies::{self, Policy},
};
use serde::Serialize;
use sqlx::FromRow;
use std::sync::Arc;
use uuid::Uuid;

use crate::extractors::AuthedUser;
use crate::studio::{current_artist_id, is_unclaimed_draft};
use crate::AppState;

/// Studio view of the artist — includes editable fields the public
/// `/v1/artists/:slug` response doesn't surface (`status`,
/// `inquiry_preferences`, `commissioning_preferences`, all timestamps).
#[derive(Debug, Serialize, FromRow)]
pub struct StudioArtist {
    pub id: Uuid,
    pub slug: String,
    pub display_name: String,
    pub bio: Option<String>,
    pub artist_statement: Option<String>,
    pub location: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub website_url: Option<String>,
    pub socials: serde_json::Value,
    pub commissioning_preferences: Option<serde_json::Value>,
    pub inquiry_preferences: serde_json::Value,
    pub status: String,
    /// T-085 — "individual" (default) or "gallery". Drives copy on
    /// public artist page + onboarding, but no downstream routing
    /// fork: same admin queue, same artwork model, same URLs.
    pub entity_type: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Response wrapper: studio artist record + lightweight stats the
/// dashboard surfaces. T-052 added `follower_count`; T-074 adds
/// `unread_inquiry_count`. Future stats join this struct without
/// changing the artist row shape.
#[derive(Debug, Serialize)]
pub struct StudioMe {
    #[serde(flatten)]
    pub artist: StudioArtist,
    pub follower_count: i32,
    /// T-086 — true when an admin is editing an unclaimed draft profile
    /// through the studio (see `users.editing_draft_artist_id`). The
    /// web studio shell shows a "you're editing a draft" banner.
    pub editing_draft: bool,
    /// T-074 — count of `inquiries` rows owned by this artist with
    /// `read_at IS NULL`. Drives the persistent unread-badge on the
    /// TopNav `Studio` link. Capped server-side at `i32::MAX`; the
    /// web client caps display at 9 ("9+") so this is effectively
    /// unbounded as far as the wire format cares.
    pub unread_inquiry_count: i32,
    /// T-096 — the caller has accepted the current terms of use. The
    /// studio's "Publish your page" button asks for them only if not.
    pub terms_accepted: bool,
}

pub async fn current_artist(
    State(state): State<Arc<AppState>>,
    AuthedUser(user): AuthedUser,
) -> Result<Json<StudioMe>, ApiError> {
    // T-086 — resolve through `current_artist_id` so an admin editing a
    // draft sees the draft here too, consistent with every other studio
    // endpoint.
    let artist_id = current_artist_id(&state.pool, &user).await?;
    let artist: StudioArtist = sqlx::query_as(
        r#"
        SELECT
            id, slug, display_name, bio, artist_statement,
            location, city, country, website_url,
            socials, commissioning_preferences, inquiry_preferences,
            status, entity_type, created_at, updated_at
        FROM artists
        WHERE id = $1
          AND deleted_at IS NULL
        "#,
    )
    .bind(artist_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    let editing_draft = user.is_admin && is_unclaimed_draft(&state.pool, artist.id).await?;

    let follower_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM follows WHERE artist_id = $1")
            .bind(artist.id)
            .fetch_one(&state.pool)
            .await
            .unwrap_or(0);

    // T-074 — unread inquiries for the TopNav badge. Filtered on
    // `delivered_at IS NOT NULL` so pending-verification inquiries
    // (which the artist hasn't been emailed about yet — see
    // T-032's deliver-to-artist job) don't pad the count with rows
    // they don't even know exist. `unwrap_or(0)` so a DB blip
    // degrades to "no badge" rather than 500 — the badge is
    // non-critical UI.
    let unread_inquiry_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM inquiries
         WHERE artist_id = $1
           AND delivered_at IS NOT NULL
           AND read_at IS NULL",
    )
    .bind(artist.id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);

    let terms_accepted =
        policies::has_accepted_current(&state.pool, user.id, Policy::Terms).await?;

    Ok(Json(StudioMe {
        terms_accepted,
        artist,
        follower_count: follower_count as i32,
        editing_draft,
        unread_inquiry_count: unread_inquiry_count as i32,
    }))
}
