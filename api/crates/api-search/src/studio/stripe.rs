//! M-01 — Stripe Connect Express onboarding for artists.
//!
//! `POST /v1/studio/stripe/onboarding-link` returns a single-use hosted-
//! onboarding URL. On first call it creates the artist's Connect Express
//! account and persists `artists.stripe_account_id`; subsequent calls
//! reuse that account. The `account.updated` webhook (M-03) later flips
//! `stripe_charges_enabled` / `stripe_payouts_enabled` once Stripe
//! finishes KYC — this endpoint only kicks the flow off.
//!
//! Gated like the rest of `/v1/studio/*`: a non-artist caller gets 404
//! (never 403), so we don't leak who is or isn't an artist. When
//! `STRIPE_SECRET_KEY` is unset the endpoint answers 503 at the entry.
//!
//! T-093: selling through Wander means accepting the seller agreement.
//! The body carries `{ "accept_seller_terms_version": "…" }` from the
//! checkbox next to the button; 400 until the current version is on file.

use axum::{extract::State, http::HeaderMap, Json};
use ml_art_core::{
    error::ApiError,
    events::extract_request_context,
    policies::{self, Policy},
    stripe::StripeClient,
};
use serde::Serialize;
use std::sync::Arc;
use uuid::Uuid;

use crate::extractors::AuthedUser;
use crate::onboarding::AcceptPolicy;
use crate::AppState;

#[derive(Debug, Serialize)]
pub struct OnboardingLink {
    /// Single-use Stripe hosted-onboarding URL. The client redirects here.
    url: String,
}

pub async fn onboarding_link(
    State(state): State<Arc<AppState>>,
    AuthedUser(user): AuthedUser,
    headers: HeaderMap,
    body: Option<Json<AcceptPolicy>>,
) -> Result<Json<OnboardingLink>, ApiError> {
    // Gate: no Stripe key configured ⇒ marketplace disabled (dev shortcut).
    let client = StripeClient::from_config(state.cfg.stripe_secret_key.as_deref())
        .ok_or_else(|| ApiError::ServiceUnavailable("stripe not configured".into()))?;

    // Resolve the caller's artist row (404 for non-artists) plus the two
    // fields we need: the country to seed the Express account, and any
    // existing account id to reuse.
    let artist: Option<(Uuid, Option<String>, Option<String>)> = sqlx::query_as(
        r#"
        SELECT id, country, stripe_account_id
        FROM artists
        WHERE user_id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?;
    let (artist_id, country, existing_account) = artist.ok_or(ApiError::NotFound)?;

    policies::accept_or_require(
        &state.pool,
        user.id,
        Policy::SellerTerms,
        body.as_ref()
            .and_then(|b| b.accept_seller_terms_version.as_deref()),
        Some(extract_request_context(&headers)),
    )
    .await?;

    // Reuse the connected account if we've already made one; otherwise
    // create + persist. The Stripe-side idempotency key (keyed on the
    // artist) is a second guard against a race creating two accounts.
    let account_id = match existing_account {
        Some(id) => id,
        None => {
            // Country seeds the Express account; artists onboarded before
            // T-085 may lack one, so default to the UK launch market.
            let country = country.as_deref().unwrap_or("GB");
            let account = client
                .create_express_account(artist_id, country, &user.email)
                .await
                .map_err(|e| ApiError::Internal(anyhow::anyhow!("stripe account create: {e}")))?;
            sqlx::query(
                "UPDATE artists SET stripe_account_id = $1, updated_at = now() WHERE id = $2",
            )
            .bind(&account.id)
            .bind(artist_id)
            .execute(&state.pool)
            .await?;
            account.id
        }
    };

    // Hosted-onboarding link. Both return + refresh point at the payouts
    // settings page: on return we show KYC status; on an expired link the
    // page just re-requests a fresh one on load.
    let payouts_url = format!("{}/studio/settings/payouts", state.cfg.web_base_url);
    let link = client
        .create_account_link(&account_id, &payouts_url, &payouts_url)
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("stripe account link: {e}")))?;

    Ok(Json(OnboardingLink { url: link.url }))
}

/// M-06 — the artist's Stripe payout status, for the payouts settings
/// page. Reflects what `account.updated` has synced so far: whether
/// onboarding was started, and whether charges + payouts are live.
#[derive(Debug, Serialize)]
pub struct PayoutStatus {
    /// A Connect account exists (onboarding has at least been started).
    pub onboarding_started: bool,
    /// Stripe has enabled charges — the artist's works become purchasable.
    pub charges_enabled: bool,
    /// Payouts to the artist's bank are enabled.
    pub payouts_enabled: bool,
    /// Only while started-but-not-live: `Some(true)` if Stripe still needs
    /// details from the artist (they left onboarding early), `Some(false)`
    /// if everything is submitted and Stripe is reviewing. `None` when it
    /// wasn't checked (live, not started, Stripe unconfigured or erroring)
    /// — the page falls back to neutral copy.
    pub details_due: Option<bool>,
    /// T-093 — the current seller agreement is on file. When false the
    /// payouts page shows the acceptance checkbox next to the button.
    pub seller_terms_accepted: bool,
}

pub async fn payout_status(
    State(state): State<Arc<AppState>>,
    AuthedUser(user): AuthedUser,
) -> Result<Json<PayoutStatus>, ApiError> {
    let row: Option<(Option<String>, bool, bool)> = sqlx::query_as(
        r#"
        SELECT stripe_account_id, stripe_charges_enabled, stripe_payouts_enabled
        FROM artists
        WHERE user_id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?;

    let (account_id, charges_enabled, payouts_enabled) = row.ok_or(ApiError::NotFound)?;

    // Only worth a Stripe round-trip in the in-between state; a failure
    // here must not break the page, so it degrades to `None`.
    let details_due = match (&account_id, charges_enabled) {
        (Some(acct), false) => {
            match StripeClient::from_config(state.cfg.stripe_secret_key.as_deref()) {
                Some(client) => match client.account_details_due(acct).await {
                    Ok(due) => Some(due),
                    Err(e) => {
                        tracing::warn!(error = %e, "payout status: stripe account lookup failed");
                        None
                    }
                },
                None => None,
            }
        }
        _ => None,
    };

    let seller_terms_accepted =
        policies::has_accepted_current(&state.pool, user.id, Policy::SellerTerms).await?;

    Ok(Json(PayoutStatus {
        onboarding_started: account_id.is_some(),
        charges_enabled,
        payouts_enabled,
        details_due,
        seller_terms_accepted,
    }))
}
