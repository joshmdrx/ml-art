//! T-093 — `POST /v1/reports`: "Report this" for artist pages and artworks.
//!
//! Anyone can report, signed in or not. The report lands in
//! `content_reports` (migration 0035) as `open`, and a
//! `ContentReportNotifyAdmins` job emails the admins so a copyright or
//! illegal-content notice is seen the same day. Admins triage on
//! `/admin/reports` (`admin::reports`).
//!
//! This endpoint is the reporting mechanism the Online Safety Act asks of
//! a user-to-user service and the notice channel for copyright takedowns
//! (the content policy at `/content-policy` points here). Rules:
//!   - The target must exist (404 otherwise), but it needn't be public —
//!     a removed or paused page can still be reported.
//!   - `copyright`, `not_their_work` and `impersonation` reports are
//!     claims about someone's rights, so they need a name, a reachable
//!     email and the good-faith statement. Other reasons can be anonymous.
//!   - Rate-limited with the inquiry policy (per hour, per caller) so the
//!     form can't be used to flood the queue.
//!
//! Failure modes: 400 for validation, 404 for an unknown target, 429
//! from the rate limiter. The job enqueue is best-effort-after-commit:
//! if it fails the report is still stored and shows in the queue.

use axum::{extract::State, http::HeaderMap, http::StatusCode, Json};
use ml_art_core::{
    error::ApiError,
    events::extract_request_context,
    jobs::{EnqueueOpts, JobEvent},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

use crate::extractors::AuthedUser;
use crate::inquiries::looks_like_email;
use crate::AppState;

const MAX_DETAILS_LEN: usize = 4_000;
const MIN_DETAILS_LEN: usize = 10;
const MAX_NAME_LEN: usize = 120;

pub const REASONS: &[&str] = &[
    "copyright",
    "not_their_work",
    "impersonation",
    "ai_undisclosed",
    "illegal",
    "offensive",
    "other",
];

/// Reasons that assert someone's rights and so need an identified,
/// reachable reporter who confirms they're acting in good faith.
const RIGHTS_REASONS: &[&str] = &["copyright", "not_their_work", "impersonation"];

#[derive(Debug, Deserialize)]
pub struct CreateReport {
    /// `artist` | `artwork`.
    pub target_kind: String,
    pub target_id: Uuid,
    pub reason: String,
    pub details: String,
    #[serde(default)]
    pub reporter_name: Option<String>,
    /// Ignored when signed in — the account email is used.
    #[serde(default)]
    pub reporter_email: Option<String>,
    #[serde(default)]
    pub good_faith_confirmed: bool,
}

#[derive(Debug, Serialize)]
pub struct ReportAck {
    pub id: Uuid,
}

pub async fn create(
    State(state): State<Arc<AppState>>,
    auth: Option<AuthedUser>,
    headers: HeaderMap,
    Json(body): Json<CreateReport>,
) -> Result<(StatusCode, Json<ReportAck>), ApiError> {
    let reason = body.reason.trim();
    if !REASONS.contains(&reason) {
        return Err(ApiError::BadRequest("reason: unknown value".into()));
    }
    let details = body.details.trim();
    if details.chars().count() < MIN_DETAILS_LEN {
        return Err(ApiError::BadRequest(
            "details: tell us a little about the problem".into(),
        ));
    }
    if details.len() > MAX_DETAILS_LEN {
        return Err(ApiError::BadRequest(format!(
            "details: keep it under {MAX_DETAILS_LEN} characters"
        )));
    }

    let user = auth.map(|AuthedUser(u)| u);
    let name = body
        .reporter_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if name.is_some_and(|n| n.len() > MAX_NAME_LEN) {
        return Err(ApiError::BadRequest("reporter_name: too long".into()));
    }
    let email: Option<String> = match &user {
        Some(u) => Some(u.email.clone()),
        None => body
            .reporter_email
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    };
    if let Some(e) = email.as_deref() {
        if !looks_like_email(e) {
            return Err(ApiError::BadRequest(
                "reporter_email: not a valid address".into(),
            ));
        }
    }

    if RIGHTS_REASONS.contains(&reason) {
        if name.is_none() {
            return Err(ApiError::BadRequest(
                "reporter_name: required for this kind of report".into(),
            ));
        }
        if email.is_none() {
            return Err(ApiError::BadRequest(
                "reporter_email: required for this kind of report".into(),
            ));
        }
        if !body.good_faith_confirmed {
            return Err(ApiError::BadRequest(
                "good_faith_confirmed: please confirm the statement".into(),
            ));
        }
    }

    let exists: bool = match body.target_kind.as_str() {
        "artist" => {
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM artists WHERE id = $1)")
                .bind(body.target_id)
                .fetch_one(&state.pool)
                .await?
        }
        "artwork" => {
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM artworks WHERE id = $1)")
                .bind(body.target_id)
                .fetch_one(&state.pool)
                .await?
        }
        _ => return Err(ApiError::BadRequest("target_kind: unknown value".into())),
    };
    if !exists {
        return Err(ApiError::NotFound);
    }

    let id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO content_reports
            (target_kind, target_id, reason, details, reporter_name,
             reporter_email, reporter_user_id, good_faith_confirmed, context)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id
        "#,
    )
    .bind(&body.target_kind)
    .bind(body.target_id)
    .bind(reason)
    .bind(details)
    .bind(name)
    .bind(email.as_deref())
    .bind(user.as_ref().map(|u| u.id))
    .bind(body.good_faith_confirmed)
    .bind(extract_request_context(&headers))
    .fetch_one(&state.pool)
    .await?;

    if let Err(e) = state
        .jobs
        .enqueue(
            JobEvent::ContentReportNotifyAdmins { report_id: id },
            EnqueueOpts {
                idempotency_key: Some(format!("content_report_notify:{id}")),
                ..Default::default()
            },
        )
        .await
    {
        // The report is stored and visible in the admin queue; a missed
        // email is recoverable, a lost report isn't.
        tracing::error!(report_id = %id, error = %e, "content report notify enqueue failed");
    }

    Ok((StatusCode::CREATED, Json(ReportAck { id })))
}
