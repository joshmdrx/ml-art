//! T-093 — admin content-report queue.
//!
//!   - `GET  /v1/admin/reports?status=open`  — open reports oldest-first
//!     (FIFO); `actioned` / `dismissed` newest-first. Each row carries
//!     enough about the target (label, public path, owner account,
//!     current state) for the admin to act from the list.
//!   - `POST /v1/admin/reports/:id/resolve`  — `{status, note}` closes a
//!     report as `actioned` (something was done — the action itself is
//!     taken with `admin::moderation` / `admin::artists`, each audited)
//!     or `dismissed` (no breach). Audited as `report.resolve`.
//!
//! Reports are filed by `crate::reports`.

use crate::extractors::AdminUser;
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    Json,
};
use ml_art_core::{
    admin::{action, audit, target},
    cursor::{CursorError, PageCursor},
    error::ApiError,
};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use std::sync::Arc;
use uuid::Uuid;

const DEFAULT_LIMIT: i64 = 24;
const MAX_LIMIT: i64 = 100;
const MAX_NOTE_LEN: usize = 2_000;

#[derive(Debug, Deserialize)]
pub struct ListParams {
    /// `open` (default) | `actioned` | `dismissed`.
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct AdminReportRow {
    pub id: Uuid,
    pub target_kind: String,
    pub target_id: Uuid,
    pub reason: String,
    pub details: String,
    pub reporter_name: Option<String>,
    pub reporter_email: Option<String>,
    pub good_faith_confirmed: bool,
    pub status: String,
    pub resolution_note: Option<String>,
    pub resolved_at: Option<chrono::DateTime<chrono::Utc>>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// "Title — Artist" for an artwork, the display name for an artist.
    pub target_label: Option<String>,
    /// Public path to view the target (may 404 if it's not public).
    pub target_path: Option<String>,
    /// The artist page involved (the target, or the artwork's artist).
    pub artist_id: Option<Uuid>,
    pub artist_status: Option<String>,
    /// Artwork state — only for artwork reports.
    pub artwork_status: Option<String>,
    pub artwork_removed: Option<bool>,
    /// The account that owns the artist page, if claimed.
    pub owner_user_id: Option<Uuid>,
    pub owner_email: Option<String>,
    pub owner_suspended: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct ListResponse {
    pub items: Vec<AdminReportRow>,
    pub next_cursor: Option<String>,
}

pub async fn list(
    State(state): State<Arc<AppState>>,
    _admin: AdminUser,
    Query(p): Query<ListParams>,
) -> Result<Json<ListResponse>, ApiError> {
    let limit = p.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset: i64 = match p.cursor.as_deref() {
        None => 0,
        Some(c) => match PageCursor::decode(c) {
            Ok(p) => p.offset,
            Err(CursorError::Malformed) => {
                return Err(ApiError::BadRequest("cursor: malformed".into()))
            }
            Err(CursorError::OutOfRange) => {
                return Err(ApiError::BadRequest("cursor: out of range".into()))
            }
        },
    };
    let status = match p.status.as_deref() {
        Some("actioned") => "actioned",
        Some("dismissed") => "dismissed",
        _ => "open",
    };
    // Open = oldest first (work the queue in order); resolved = newest.
    let order = if status == "open" { "ASC" } else { "DESC" };

    let sql = format!(
        r#"
        SELECT
            r.id, r.target_kind, r.target_id, r.reason, r.details,
            r.reporter_name, r.reporter_email, r.good_faith_confirmed,
            r.status, r.resolution_note, r.resolved_at, r.created_at,
            CASE r.target_kind
              WHEN 'artist'  THEN ar.display_name
              WHEN 'artwork' THEN COALESCE(aw.title, 'Untitled') || ' — ' || ar.display_name
            END AS target_label,
            CASE r.target_kind
              WHEN 'artist'  THEN '/artists/' || ar.slug
              WHEN 'artwork' THEN '/artworks/' || aw.id
            END AS target_path,
            ar.id AS artist_id,
            ar.status AS artist_status,
            aw.status AS artwork_status,
            CASE WHEN aw.id IS NULL THEN NULL
                 ELSE aw.removed_by_admin_at IS NOT NULL END AS artwork_removed,
            u.id AS owner_user_id,
            u.email AS owner_email,
            CASE WHEN u.id IS NULL THEN NULL
                 ELSE u.suspended_at IS NOT NULL END AS owner_suspended
        FROM content_reports r
        LEFT JOIN artworks aw ON r.target_kind = 'artwork' AND aw.id = r.target_id
        LEFT JOIN artists ar ON ar.id = CASE r.target_kind
                                          WHEN 'artist' THEN r.target_id
                                          ELSE aw.artist_id END
        LEFT JOIN users u ON u.id = ar.user_id
        WHERE r.status = $1
        ORDER BY r.created_at {order}
        LIMIT $2 OFFSET $3
        "#
    );
    let rows: Vec<AdminReportRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(status)
        .bind(limit + 1)
        .bind(offset)
        .fetch_all(&state.pool)
        .await?;

    let has_next = rows.len() > limit as usize;
    let items: Vec<AdminReportRow> = rows.into_iter().take(limit as usize).collect();
    let next_cursor = has_next.then(|| PageCursor::from_offset(offset + limit).encode());
    Ok(Json(ListResponse { items, next_cursor }))
}

#[derive(Debug, Deserialize)]
pub struct ResolveBody {
    /// `actioned` | `dismissed`.
    pub status: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct ReportStatusRow {
    pub id: Uuid,
    pub status: String,
    pub resolution_note: Option<String>,
}

pub async fn resolve(
    State(state): State<Arc<AppState>>,
    AdminUser(admin): AdminUser,
    Path(id): Path<Uuid>,
    Json(body): Json<ResolveBody>,
) -> Result<Json<ReportStatusRow>, ApiError> {
    if !matches!(body.status.as_str(), "actioned" | "dismissed") {
        return Err(ApiError::BadRequest(
            "status: must be actioned or dismissed".into(),
        ));
    }
    let note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if note.is_some_and(|n| n.len() > MAX_NOTE_LEN) {
        return Err(ApiError::BadRequest("note: too long".into()));
    }

    let before: ReportStatusRow =
        sqlx::query_as("SELECT id, status, resolution_note FROM content_reports WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or(ApiError::NotFound)?;
    if before.status == body.status && before.resolution_note.as_deref() == note {
        return Ok(Json(before));
    }

    let after = ReportStatusRow {
        id,
        status: body.status.clone(),
        resolution_note: note.map(str::to_string),
    };
    audit::record(
        &state.pool,
        Some(admin.id),
        action::REPORT_RESOLVE,
        target::REPORT,
        Some(id),
        Some(&before),
        Some(&after),
        None,
    )
    .await?;

    let updated: ReportStatusRow = sqlx::query_as(
        r#"
        UPDATE content_reports
        SET status = $2, resolution_note = $3, resolved_by = $4,
            resolved_at = now(), updated_at = now()
        WHERE id = $1
        RETURNING id, status, resolution_note
        "#,
    )
    .bind(id)
    .bind(&body.status)
    .bind(note)
    .bind(admin.id)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(updated))
}
