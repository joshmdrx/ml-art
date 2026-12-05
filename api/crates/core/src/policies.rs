//! T-093 — policy versions and acceptance records.
//!
//! Wander's terms are only enforceable if we can show who agreed to
//! which version and when. Each policy has a version string (the date it
//! took effect); acceptances are rows in `policy_acceptances`
//! (migration 0036), append-only.
//!
//! The web app shows the same version strings on the policy pages
//! (`web/src/lib/policies.ts`) and sends the one the person saw. If a
//! policy changes between page load and submit, [`record`] refuses the
//! stale version with a 409 so nobody is recorded as accepting text
//! they never saw. Bump both files together when a policy changes.
//!
//! Callers:
//!   - `onboarding::complete` — artist must accept the terms to publish.
//!   - `preview::claim` — claiming a draft page accepts the terms.
//!   - `studio::stripe::onboarding_link` — selling needs the seller terms.

use crate::error::ApiError;
use sqlx::PgPool;
use uuid::Uuid;

/// Current version of the Terms of use (`/terms`).
pub const TERMS_VERSION: &str = "2026-12-05";
/// Current version of the Seller agreement (`/seller-terms`).
pub const SELLER_TERMS_VERSION: &str = "2026-11-27";

/// Who the person is contracting with (operator name + geographic
/// address), stored as `context.operator` on every acceptance. Read from
/// `OPERATOR_DETAILS`, which `config::bootstrap_ssm` loads from
/// `/ml-art-prod/operator_details`; the web reads the same value for the
/// line next to each checkbox. Kept out of the repo so the address isn't
/// public (decisions.md 2026-12-05). `None` when unset (local dev, tests).
pub fn operator() -> Option<String> {
    std::env::var("OPERATOR_DETAILS")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Terms,
    SellerTerms,
}

impl Policy {
    /// Value stored in `policy_acceptances.policy`.
    pub fn as_str(self) -> &'static str {
        match self {
            Policy::Terms => "terms",
            Policy::SellerTerms => "seller_terms",
        }
    }

    pub fn current_version(self) -> &'static str {
        match self {
            Policy::Terms => TERMS_VERSION,
            Policy::SellerTerms => SELLER_TERMS_VERSION,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Policy::Terms => "terms of use",
            Policy::SellerTerms => "seller agreement",
        }
    }
}

/// Record that `user_id` accepted `version` of `policy`. Idempotent:
/// accepting the same version twice keeps the first row (and its
/// timestamp). `None` means the client didn't send an acceptance — the
/// caller decides whether one is required via [`require_current`].
///
/// 409 when `version` isn't the current one (the page was stale).
/// [`operator`] is added to `context` so the record names both parties.
pub async fn record(
    pool: &PgPool,
    user_id: Uuid,
    policy: Policy,
    version: &str,
    context: Option<serde_json::Value>,
) -> Result<(), ApiError> {
    if version != policy.current_version() {
        return Err(ApiError::Conflict(format!(
            "the {} have been updated since this page loaded; reload and review them before accepting",
            policy.label()
        )));
    }
    let mut context = match context {
        Some(serde_json::Value::Object(m)) => m,
        Some(other) => {
            let mut m = serde_json::Map::new();
            m.insert("request".into(), other);
            m
        }
        None => serde_json::Map::new(),
    };
    if let Some(op) = operator() {
        context.insert("operator".into(), op.into());
    }
    sqlx::query(
        r#"
        INSERT INTO policy_acceptances (user_id, policy, version, context)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (user_id, policy, version) DO NOTHING
        "#,
    )
    .bind(user_id)
    .bind(policy.as_str())
    .bind(version)
    .bind(serde_json::Value::Object(context))
    .execute(pool)
    .await?;
    Ok(())
}

/// Whether `user_id` has accepted the current version of `policy`.
pub async fn has_accepted_current(
    pool: &PgPool,
    user_id: Uuid,
    policy: Policy,
) -> Result<bool, ApiError> {
    let found: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM policy_acceptances
            WHERE user_id = $1 AND policy = $2 AND version = $3
        )
        "#,
    )
    .bind(user_id)
    .bind(policy.as_str())
    .bind(policy.current_version())
    .fetch_one(pool)
    .await?;
    Ok(found)
}

/// Record `accepted_version` if the client sent one, then require that
/// the current version is on file. 400 when it isn't, with a message the
/// web layer can show next to the checkbox.
pub async fn accept_or_require(
    pool: &PgPool,
    user_id: Uuid,
    policy: Policy,
    accepted_version: Option<&str>,
    context: Option<serde_json::Value>,
) -> Result<(), ApiError> {
    if let Some(v) = accepted_version {
        record(pool, user_id, policy, v, context).await?;
    }
    if !has_accepted_current(pool, user_id, policy).await? {
        return Err(ApiError::BadRequest(format!(
            "please read and accept the {} to continue",
            policy.label()
        )));
    }
    Ok(())
}
