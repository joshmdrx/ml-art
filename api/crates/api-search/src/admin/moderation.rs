//! T-093 — admin trust-and-safety actions on single artworks and accounts.
//!
//!   - `POST /v1/admin/artworks/:id/remove`   — `{reason}`: archive the
//!     artwork and lock it (`removed_by_admin_at`), so it leaves every
//!     public surface and the artist can't republish it. For copyright
//!     notices, not-their-work and policy breaches.
//!   - `POST /v1/admin/artworks/:id/restore`  — clear the lock. The work
//!     stays archived; the artist republishes it if they want it back.
//!   - `POST /v1/admin/users/:id/suspend`     — `{reason}`: every
//!     authenticated API call from the account answers 403
//!     (`core::auth::authenticate`), and its artist page, if active, is
//!     paused in the same step.
//!   - `POST /v1/admin/users/:id/unsuspend`   — lift the suspension. The
//!     artist page stays paused; unpause it separately on /admin/artists
//!     once you're satisfied (deliberately two decisions).
//!
//! All audited (`artwork.remove` / `artwork.restore` / `user.suspend` /
//! `user.unsuspend`, plus `artist.pause` when suspension pauses a page).
//! Admins can't suspend themselves or another admin (409) — demote first.
//! Re-applying an action that's already in effect is a no-op without an
//! audit row, matching `admin::artists::transition`.

use crate::extractors::AdminUser;
use crate::AppState;
use axum::{
    extract::{Path, State},
    Json,
};
use ml_art_core::{
    admin::{action, audit, target},
    error::ApiError,
};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use std::sync::Arc;
use uuid::Uuid;

const MAX_REASON_LEN: usize = 1_000;

#[derive(Debug, Deserialize)]
pub struct ReasonBody {
    pub reason: String,
}

fn validate_reason(raw: &str) -> Result<&str, ApiError> {
    let r = raw.trim();
    if r.is_empty() {
        return Err(ApiError::BadRequest("reason: required".into()));
    }
    if r.len() > MAX_REASON_LEN {
        return Err(ApiError::BadRequest("reason: too long".into()));
    }
    Ok(r)
}

// ─────────────────────────────────────────────────────────────────────────────
// Artworks
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, FromRow)]
pub struct ArtworkModerationRow {
    pub id: Uuid,
    pub status: String,
    pub removed: bool,
    pub removed_reason: Option<String>,
}

async fn load_artwork(state: &AppState, id: Uuid) -> Result<ArtworkModerationRow, ApiError> {
    sqlx::query_as(
        r#"
        SELECT id, status, removed_by_admin_at IS NOT NULL AS removed, removed_reason
        FROM artworks WHERE id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)
}

pub async fn remove_artwork(
    State(state): State<Arc<AppState>>,
    AdminUser(admin): AdminUser,
    Path(id): Path<Uuid>,
    Json(body): Json<ReasonBody>,
) -> Result<Json<ArtworkModerationRow>, ApiError> {
    let reason = validate_reason(&body.reason)?;
    let before = load_artwork(&state, id).await?;
    if before.removed {
        return Ok(Json(before));
    }
    let after = ArtworkModerationRow {
        id,
        status: "archived".into(),
        removed: true,
        removed_reason: Some(reason.to_string()),
    };
    audit::record(
        &state.pool,
        Some(admin.id),
        action::ARTWORK_REMOVE,
        target::ARTWORK,
        Some(id),
        Some(&before),
        Some(&after),
        None,
    )
    .await?;
    let updated = sqlx::query_as(
        r#"
        UPDATE artworks
        SET status = 'archived', removed_by_admin_at = now(),
            removed_reason = $2, updated_at = now()
        WHERE id = $1 AND deleted_at IS NULL
        RETURNING id, status, true AS removed, removed_reason
        "#,
    )
    .bind(id)
    .bind(reason)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(updated))
}

pub async fn restore_artwork(
    State(state): State<Arc<AppState>>,
    AdminUser(admin): AdminUser,
    Path(id): Path<Uuid>,
) -> Result<Json<ArtworkModerationRow>, ApiError> {
    let before = load_artwork(&state, id).await?;
    if !before.removed {
        return Ok(Json(before));
    }
    let after = ArtworkModerationRow {
        id,
        status: before.status.clone(),
        removed: false,
        removed_reason: None,
    };
    audit::record(
        &state.pool,
        Some(admin.id),
        action::ARTWORK_RESTORE,
        target::ARTWORK,
        Some(id),
        Some(&before),
        Some(&after),
        None,
    )
    .await?;
    let updated = sqlx::query_as(
        r#"
        UPDATE artworks
        SET removed_by_admin_at = NULL, removed_reason = NULL, updated_at = now()
        WHERE id = $1 AND deleted_at IS NULL
        RETURNING id, status, false AS removed, removed_reason
        "#,
    )
    .bind(id)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(updated))
}

// ─────────────────────────────────────────────────────────────────────────────
// Accounts
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Serialize, FromRow)]
pub struct UserModerationRow {
    pub id: Uuid,
    pub suspended: bool,
    pub suspended_reason: Option<String>,
}

#[derive(Debug, Serialize, FromRow, Clone)]
struct ArtistStatus {
    id: Uuid,
    status: String,
}

pub async fn suspend_user(
    State(state): State<Arc<AppState>>,
    AdminUser(admin): AdminUser,
    Path(id): Path<Uuid>,
    Json(body): Json<ReasonBody>,
) -> Result<Json<UserModerationRow>, ApiError> {
    let reason = validate_reason(&body.reason)?;
    let (before, is_admin): (UserModerationRow, bool) = sqlx::query_as::<
        _,
        (Uuid, bool, Option<String>, bool),
    >(
        "SELECT id, suspended_at IS NOT NULL, suspended_reason, is_admin FROM users WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .map(|(id, suspended, suspended_reason, is_admin)| {
        (
            UserModerationRow {
                id,
                suspended,
                suspended_reason,
            },
            is_admin,
        )
    })
    .ok_or(ApiError::NotFound)?;
    if is_admin {
        return Err(ApiError::Conflict(
            "admins can't be suspended; remove their admin role first".into(),
        ));
    }
    if before.suspended {
        return Ok(Json(before));
    }

    let after = UserModerationRow {
        id,
        suspended: true,
        suspended_reason: Some(reason.to_string()),
    };
    audit::record(
        &state.pool,
        Some(admin.id),
        action::USER_SUSPEND,
        target::USER,
        Some(id),
        Some(&before),
        Some(&after),
        None,
    )
    .await?;

    // Pause the account's live artist page too, audited as its own step.
    let artist: Option<ArtistStatus> = sqlx::query_as(
        "SELECT id, status FROM artists WHERE user_id = $1 AND deleted_at IS NULL AND status = 'active'",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    if let Some(a) = &artist {
        audit::record(
            &state.pool,
            Some(admin.id),
            action::ARTIST_PAUSE,
            target::ARTIST,
            Some(a.id),
            Some(a),
            Some(&ArtistStatus {
                id: a.id,
                status: "paused".into(),
            }),
            Some(serde_json::json!({ "via": "user.suspend" })),
        )
        .await?;
    }

    let mut tx = state.pool.begin().await?;
    let updated: UserModerationRow = sqlx::query_as(
        r#"
        UPDATE users SET suspended_at = now(), suspended_reason = $2, updated_at = now()
        WHERE id = $1
        RETURNING id, true AS suspended, suspended_reason
        "#,
    )
    .bind(id)
    .bind(reason)
    .fetch_one(&mut *tx)
    .await?;
    if let Some(a) = artist {
        sqlx::query(
            "UPDATE artists SET status = 'paused', updated_at = now() WHERE id = $1 AND status = 'active'",
        )
        .bind(a.id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(Json(updated))
}

pub async fn unsuspend_user(
    State(state): State<Arc<AppState>>,
    AdminUser(admin): AdminUser,
    Path(id): Path<Uuid>,
) -> Result<Json<UserModerationRow>, ApiError> {
    let before: UserModerationRow = sqlx::query_as(
        "SELECT id, suspended_at IS NOT NULL AS suspended, suspended_reason FROM users WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(ApiError::NotFound)?;
    if !before.suspended {
        return Ok(Json(before));
    }
    let after = UserModerationRow {
        id,
        suspended: false,
        suspended_reason: None,
    };
    audit::record(
        &state.pool,
        Some(admin.id),
        action::USER_UNSUSPEND,
        target::USER,
        Some(id),
        Some(&before),
        Some(&after),
        None,
    )
    .await?;
    let updated = sqlx::query_as(
        r#"
        UPDATE users SET suspended_at = NULL, suspended_reason = NULL, updated_at = now()
        WHERE id = $1
        RETURNING id, false AS suspended, suspended_reason
        "#,
    )
    .bind(id)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(updated))
}
