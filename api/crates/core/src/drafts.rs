//! T-093 — automatic expiry of unclaimed draft pages (T-086).
//!
//! Draft pages built ahead of an organisation's yes (decisions.md
//! 2026-11-26) reproduce their images without consent, privately. The
//! content policy promises they don't linger: a preview link lasts 60
//! days (`admin::drafts::PREVIEW_LINK_DAYS`), and once it has expired —
//! and an admin hasn't re-shared the draft with a fresh link — the draft
//! is taken down the same way the organisation's own "remove" button
//! does it (soft-delete the artist row and its artworks, revoke links,
//! end admin editing sessions).
//!
//! Called daily by `JobEvent::DraftsExpireKickoff` (EventBridge → SQS).
//! Drafts that were never shared (no link at all) are an admin's work in
//! progress and are left alone. Each takedown writes a system audit row
//! (`draft.takedown`, `via: expiry`). Idempotent: a re-run finds nothing.

use crate::admin::{action, audit, target};
use crate::error::ApiError;
use sqlx::PgPool;
use uuid::Uuid;

/// Take down every unclaimed draft whose newest preview link has expired.
/// Returns how many were removed.
pub async fn expire_unclaimed(pool: &PgPool) -> Result<usize, ApiError> {
    let due: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT ar.id
        FROM artists ar
        WHERE ar.is_prebuilt AND ar.user_id IS NULL AND ar.deleted_at IS NULL
          AND EXISTS (SELECT 1 FROM artist_preview_links l WHERE l.artist_id = ar.id)
          AND NOT EXISTS (
              SELECT 1 FROM artist_preview_links l
              WHERE l.artist_id = ar.id
                AND l.revoked_at IS NULL AND l.claimed_at IS NULL
                AND l.expires_at > now()
          )
        "#,
    )
    .fetch_all(pool)
    .await?;

    for &artist_id in &due {
        audit::record(
            pool,
            None,
            action::DRAFT_TAKEDOWN,
            target::ARTIST,
            Some(artist_id),
            None::<&()>,
            None::<&()>,
            Some(serde_json::json!({ "via": "expiry" })),
        )
        .await?;

        let mut tx = pool.begin().await?;
        // Re-check the unclaimed condition under the write: a claim may
        // have landed between the scan and now.
        let removed = sqlx::query(
            r#"
            UPDATE artists SET deleted_at = now(), updated_at = now()
            WHERE id = $1 AND is_prebuilt AND user_id IS NULL AND deleted_at IS NULL
            "#,
        )
        .bind(artist_id)
        .execute(&mut *tx)
        .await?;
        if removed.rows_affected() == 0 {
            continue;
        }
        sqlx::query(
            "UPDATE artworks SET deleted_at = now(), updated_at = now()
             WHERE artist_id = $1 AND deleted_at IS NULL",
        )
        .bind(artist_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE artist_preview_links SET revoked_at = now(), updated_at = now()
             WHERE artist_id = $1 AND revoked_at IS NULL AND claimed_at IS NULL",
        )
        .bind(artist_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE users SET editing_draft_artist_id = NULL, updated_at = now()
             WHERE editing_draft_artist_id = $1",
        )
        .bind(artist_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::info!(%artist_id, "expired unclaimed draft taken down");
    }
    Ok(due.len())
}
