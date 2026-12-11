//! Background side of the shop import (T-095).
//!
//! Three jobs, all idempotent:
//!
//!   - [`run`] (`ShopImportRun`): read the shop's feed, write one
//!     `shop_import_items` row per product, enqueue one
//!     `ShopImportItem` each. On a daily sync it also archives works
//!     whose product has gone from the shop.
//!   - [`item`] (`ShopImportItem`): create or update the artwork for one
//!     product. New works get their images copied into our bucket
//!     (Wander doesn't hotlink shop images), embedded for visual search
//!     and queued for moderation. Existing works only have price,
//!     currency, availability and shop link refreshed — everything else
//!     is the owner's once imported.
//!   - [`sync_kickoff`] (`ShopSyncKickoff`, daily): start a sync run for
//!     every shop with sync switched on.
//!
//! One product per job keeps each job well inside the Lambda timeout and
//! means a retry only repeats the product that failed. An item that
//! fails is marked `failed` with the reason and the run carries on; a
//! re-import retries it (and re-tries images for works that ended up
//! without one).

use super::parse::{orient_sizes, parse_product};
use super::{fetch_products, Platform, Product};
use crate::jobs::{EnqueueOpts, JobEvent, JobsDeps};
use crate::object_store::Retention;
use std::collections::HashSet;
use uuid::Uuid;

const IMAGE_MAX_BYTES: usize = 10 * 1024 * 1024;

#[derive(sqlx::FromRow)]
struct RunRow {
    trigger: String,
    source_id: Uuid,
    artist_id: Uuid,
    platform: String,
    shop_url: String,
    currency: String,
}

/// `ShopImportRun`: read the feed and fan out one job per product.
pub async fn run(deps: &JobsDeps, run_id: Uuid) -> anyhow::Result<()> {
    let row: Option<RunRow> = sqlx::query_as(
        r#"
        SELECT r.trigger, s.id AS source_id, s.artist_id, s.platform,
               s.shop_url, s.currency
          FROM shop_import_runs r
          JOIN shop_sources s ON s.id = r.source_id
         WHERE r.id = $1 AND s.deleted_at IS NULL
        "#,
    )
    .bind(run_id)
    .fetch_optional(&deps.pool)
    .await?;
    let Some(row) = row else {
        return Ok(()); // source disconnected since; nothing to do
    };
    // Claim the run atomically. A run left `running` with no items is
    // one whose Lambda timed out while reading the shop: SQS redelivers
    // it after the visibility timeout and it's safe to start again.
    let claimed: Option<Uuid> = sqlx::query_scalar(
        r#"
        UPDATE shop_import_runs
           SET status = 'running', started_at = now(), updated_at = now()
         WHERE id = $1
           AND (status = 'queued'
                OR (status = 'running'
                    AND started_at < now() - interval '5 minutes'
                    AND NOT EXISTS (SELECT 1 FROM shop_import_items WHERE run_id = $1)))
        RETURNING id
        "#,
    )
    .bind(run_id)
    .fetch_optional(&deps.pool)
    .await?;
    if claimed.is_none() {
        return Ok(()); // already ran (duplicate delivery)
    }

    let platform = Platform::parse(&row.platform).unwrap_or(Platform::Bigcartel);
    let products = match fetch_products(&deps.fetcher, platform, &row.shop_url, &row.currency).await
    {
        Ok((p, _)) => p,
        Err(e) => {
            finish(deps, run_id, "failed", Some(&e.to_string())).await?;
            return Ok(());
        }
    };

    let mut tx = deps.pool.begin().await?;
    let mut item_ids = Vec::with_capacity(products.len());
    for p in &products {
        let id: Option<Uuid> = sqlx::query_scalar(
            r#"
            INSERT INTO shop_import_items (run_id, source_product_id, payload)
            VALUES ($1, $2, $3)
            ON CONFLICT (run_id, source_product_id) DO NOTHING
            RETURNING id
            "#,
        )
        .bind(run_id)
        .bind(&p.source_product_id)
        .bind(serde_json::to_value(p)?)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(id) = id {
            item_ids.push(id);
        }
    }
    sqlx::query("UPDATE shop_import_runs SET total = $2, updated_at = now() WHERE id = $1")
        .bind(run_id)
        .bind(products.len() as i32)
        .execute(&mut *tx)
        .await?;

    // A sync archives works whose product has left the shop. Skipped
    // when the feed came back empty: an outage or a shop being rebuilt
    // shouldn't take a whole page down.
    if row.trigger == "sync" && !products.is_empty() {
        let live: Vec<String> = products
            .iter()
            .map(|p| p.source_product_id.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        sqlx::query(
            r#"
            UPDATE artworks
               SET status = 'archived', shop_archived_from = status, updated_at = now()
             WHERE shop_source_id = $1
               AND artist_id = $2
               AND deleted_at IS NULL
               AND status <> 'archived'
               AND NOT (shop_product_id = ANY($3))
            "#,
        )
        .bind(row.source_id)
        .bind(row.artist_id)
        .bind(&live)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("UPDATE shop_sources SET last_synced_at = now(), updated_at = now() WHERE id = $1")
        .bind(row.source_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    for id in &item_ids {
        deps.jobs
            .enqueue(
                JobEvent::ShopImportItem { item_id: *id },
                EnqueueOpts {
                    idempotency_key: Some(format!("shop_import_item:{id}")),
                    ..Default::default()
                },
            )
            .await?;
    }
    maybe_finish(deps, run_id).await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct ItemRow {
    status: String,
    payload: serde_json::Value,
    run_id: Uuid,
    publish: bool,
    source_id: Uuid,
    artist_id: Uuid,
    entity_type: String,
}

/// `ShopImportItem`: create or refresh the artwork for one product.
pub async fn item(deps: &JobsDeps, item_id: Uuid) -> anyhow::Result<()> {
    let row: Option<ItemRow> = sqlx::query_as(
        r#"
        SELECT i.status, i.payload, i.run_id, r.publish, s.id AS source_id,
               s.artist_id, ar.entity_type
          FROM shop_import_items i
          JOIN shop_import_runs r ON r.id = i.run_id
          JOIN shop_sources s ON s.id = r.source_id
          JOIN artists ar ON ar.id = s.artist_id
         WHERE i.id = $1 AND s.deleted_at IS NULL AND ar.deleted_at IS NULL
        "#,
    )
    .bind(item_id)
    .fetch_optional(&deps.pool)
    .await?;
    let Some(row) = row else {
        return Ok(());
    };
    if row.status != "pending" {
        return Ok(());
    }
    let product: Product = serde_json::from_value(row.payload.clone())?;

    let outcome = match crate::shop_import::parse::skip_reason(&product) {
        Some(reason) => Err(ItemError::skip(reason)),
        None => import_one(deps, &row, &product).await,
    };
    let (status, artwork_id, error) = match outcome {
        Ok((status, id)) => (status, Some(id), None),
        Err(ItemError {
            artwork_id,
            message,
            skipped,
        }) => (
            if skipped { "skipped" } else { "failed" },
            artwork_id,
            Some(message),
        ),
    };
    sqlx::query(
        "UPDATE shop_import_items SET status = $2, artwork_id = $3, error = $4, updated_at = now() WHERE id = $1",
    )
    .bind(item_id)
    .bind(status)
    .bind(artwork_id)
    .bind(error)
    .execute(&deps.pool)
    .await?;
    maybe_finish(deps, row.run_id).await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct ExistingRow {
    id: Uuid,
    price_cents: Option<i64>,
    currency: String,
    availability: String,
    external_url: Option<String>,
    status: String,
    /// What the shop said last time (0044); `shop_currency` NULL = never
    /// recorded, so treat Wander's values as the shop's.
    shop_price_cents: Option<i64>,
    shop_currency: Option<String>,
    shop_availability: Option<String>,
    shop_archived_from: Option<String>,
    deleted: bool,
    removed: bool,
    sold_on_wander: bool,
    no_dims: bool,
    has_image: bool,
}

/// The fields a sync may set on an existing work.
#[derive(Debug, PartialEq)]
struct Synced<'a> {
    price_cents: Option<i64>,
    currency: String,
    availability: &'a str,
    status: &'a str,
}

/// Decide what a sync writes, field by field. The shop wins only where
/// Wander still shows what the shop last said: a price the owner changed
/// in the studio stays, and so does a sale made through Wander. A work
/// the sync archived because its listing left the shop comes back as it
/// was when the listing returns.
fn sync_fields<'a>(
    e: &'a ExistingRow,
    shop_price: Option<i64>,
    shop_currency: &str,
    shop_avail: &'a str,
) -> Synced<'a> {
    // Before 0044 nothing was recorded: Wander's values are the shop's.
    let known = e.shop_currency.is_some();
    let price_edited = known
        && (e.price_cents != e.shop_price_cents || Some(&e.currency) != e.shop_currency.as_ref());
    let avail_edited = known && Some(&e.availability) != e.shop_availability.as_ref();
    let (price_cents, currency) = if price_edited {
        (e.price_cents, e.currency.clone())
    } else {
        (shop_price, shop_currency.to_string())
    };
    let availability = if avail_edited || (e.sold_on_wander && e.availability == "sold") {
        e.availability.as_str()
    } else {
        shop_avail
    };
    let status = match (e.status.as_str(), e.shop_archived_from.as_deref()) {
        ("archived", Some(was)) => was,
        (s, _) => s,
    };
    Synced {
        price_cents,
        currency,
        availability,
        status,
    }
}

struct ItemError {
    artwork_id: Option<Uuid>,
    message: String,
    /// Not an error: the product isn't something to list (a book, a
    /// gift card, a listing with no picture).
    skipped: bool,
}

impl ItemError {
    fn skip(reason: &str) -> Self {
        ItemError {
            artwork_id: None,
            message: reason.to_string(),
            skipped: true,
        }
    }
}

impl<E: std::fmt::Display> From<E> for ItemError {
    fn from(e: E) -> Self {
        ItemError {
            artwork_id: None,
            message: e.to_string(),
            skipped: false,
        }
    }
}

async fn import_one(
    deps: &JobsDeps,
    row: &ItemRow,
    p: &Product,
) -> Result<(&'static str, Uuid), ItemError> {
    let availability = if p.sold_out {
        "sold"
    } else if p.price_cents.is_some() {
        "available"
    } else {
        "inquire"
    };
    let price_gbp =
        crate::fx::compute_price_gbp_cents(&deps.pool, p.price_cents, &p.currency).await?;

    // Deleted rows count too: a work the owner deleted from Wander stays
    // deleted rather than coming back as a new draft tomorrow.
    let existing: Option<ExistingRow> = sqlx::query_as(
        r#"
        SELECT a.id, a.price_cents, a.currency, a.availability, a.external_url, a.status,
               a.shop_price_cents, a.shop_currency, a.shop_availability, a.shop_archived_from,
               a.deleted_at IS NOT NULL AS deleted,
               a.removed_by_admin_at IS NOT NULL AS removed,
               EXISTS (SELECT 1 FROM orders o WHERE o.artwork_id = a.id
                         AND o.status IN ('paid', 'shipped', 'delivered', 'disputed'))
                   AS sold_on_wander,
               a.dimensions IS NULL AS no_dims,
               EXISTS (SELECT 1 FROM artwork_images ai WHERE ai.artwork_id = a.id AND ai.is_primary)
                   AS has_image
          FROM artworks a
         WHERE a.shop_source_id = $1 AND a.shop_product_id = $2
         ORDER BY a.deleted_at IS NULL DESC, a.created_at DESC
         LIMIT 1
        "#,
    )
    .bind(row.source_id)
    .bind(&p.source_product_id)
    .fetch_optional(&deps.pool)
    .await?;

    if let Some(e) = existing {
        let id = e.id;
        if e.deleted || e.removed {
            return Ok(("unchanged", id)); // the owner or Wander took it down
        }
        let next = sync_fields(&e, p.price_cents, &p.currency, availability);
        let changed = next.price_cents != e.price_cents
            || next.currency != e.currency
            || next.availability != e.availability
            || next.status != e.status
            || e.external_url != p.url;
        let price_gbp = if next.currency == p.currency && next.price_cents == p.price_cents {
            price_gbp
        } else {
            crate::fx::compute_price_gbp_cents(&deps.pool, next.price_cents, &next.currency).await?
        };
        sqlx::query(
            r#"
            UPDATE artworks
               SET price_cents = $2, currency = $3, availability = $4,
                   external_url = $5, price_gbp_cents = $6, status = $7,
                   shop_archived_from = CASE WHEN $7 = 'archived' THEN shop_archived_from END,
                   shop_price_cents = $8, shop_currency = $9, shop_availability = $10,
                   updated_at = CASE WHEN $11 THEN now() ELSE updated_at END
             WHERE id = $1
            "#,
        )
        .bind(id)
        .bind(next.price_cents)
        .bind(&next.currency)
        .bind(next.availability)
        .bind(&p.url)
        .bind(price_gbp)
        .bind(next.status)
        .bind(p.price_cents)
        .bind(&p.currency)
        .bind(availability)
        .bind(changed)
        .execute(&deps.pool)
        .await?;
        if !e.has_image {
            // An earlier run created the work but its images never
            // arrived: finish it, sizes included unless set since.
            let sizes = if e.no_dims {
                Some(parse_product(p).sizes_cm)
            } else {
                None
            };
            attach_images(deps, row.artist_id, id, p, sizes.as_deref())
                .await
                .map_err(|e| ItemError {
                    artwork_id: Some(id),
                    message: e.to_string(),
                    skipped: false,
                })?;
            return Ok(("updated", id));
        }
        return Ok((if changed { "updated" } else { "unchanged" }, id));
    }

    if p.image_urls.is_empty() {
        return Err(ItemError::skip("No picture in the shop listing"));
    }
    let parsed = parse_product(p);
    // A credit only makes sense on a gallery's page; on an artist's own
    // page the owner made the work.
    let creator = if row.entity_type == "gallery" {
        parsed.creator_name.clone()
    } else {
        None
    };
    let status = if row.publish { "published" } else { "draft" };

    let inserted: Option<Uuid> = sqlx::query_scalar(
        r#"
        INSERT INTO artworks (
            artist_id, title, description, year_created, medium, medium_category,
            price_cents, currency, availability, external_url, status, price_gbp_cents,
            creator_name, shop_source_id, shop_product_id, published_at,
            shop_price_cents, shop_currency, shop_availability
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15,
                CASE WHEN $11 = 'published' THEN now() END, $7, $8, $9)
        ON CONFLICT (shop_source_id, shop_product_id)
            WHERE shop_source_id IS NOT NULL AND deleted_at IS NULL
            DO NOTHING
        RETURNING id
        "#,
    )
    .bind(row.artist_id)
    .bind(&parsed.title)
    .bind(&parsed.description)
    .bind(parsed.year_created)
    .bind(&parsed.medium)
    .bind(parsed.medium_category)
    .bind(p.price_cents)
    .bind(&p.currency)
    .bind(availability)
    .bind(&p.url)
    .bind(status)
    .bind(price_gbp)
    .bind(&creator)
    .bind(row.source_id)
    .bind(&p.source_product_id)
    .fetch_optional(&deps.pool)
    .await?;
    let Some(id) = inserted else {
        // Lost a race with a parallel run for the same product; the
        // other run owns the images.
        let id: Uuid = sqlx::query_scalar(
            "SELECT id FROM artworks WHERE shop_source_id = $1 AND shop_product_id = $2 AND deleted_at IS NULL",
        )
        .bind(row.source_id)
        .bind(&p.source_product_id)
        .fetch_one(&deps.pool)
        .await?;
        return Ok(("unchanged", id));
    };

    attach_images(deps, row.artist_id, id, p, Some(&parsed.sizes_cm))
        .await
        .map_err(|e| ItemError {
            artwork_id: Some(id),
            message: e.to_string(),
            skipped: false,
        })?;
    Ok(("created", id))
}

/// Copy the product's images into our bucket and attach them. The first
/// is primary: it's embedded for visual search and, when `sizes_cm` is
/// given, orients the written sizes into the artwork's dimensions.
async fn attach_images(
    deps: &JobsDeps,
    artist_id: Uuid,
    artwork_id: Uuid,
    p: &Product,
    sizes_cm: Option<&[f64]>,
) -> anyhow::Result<()> {
    if p.image_urls.is_empty() {
        anyhow::bail!("the product has no images");
    }
    let mut attached = 0;
    let mut last_err = None;
    for (i, url) in p.image_urls.iter().enumerate() {
        let got = match deps.fetcher.get(url, IMAGE_MAX_BYTES).await {
            Ok(g) => g,
            Err(e) => {
                last_err = Some(format!("image {}: {e}", i + 1));
                continue;
            }
        };
        let Some((mime, ext)) = image_type(&got.content_type, &got.bytes) else {
            last_err = Some(format!("image {}: not a JPEG, PNG or WebP", i + 1));
            continue;
        };
        let wh = crate::images::probe_image_dimensions(&got.bytes);
        let key = format!("uploads/shop/{artist_id}/{artwork_id}-{i}.{ext}");
        let is_primary = attached == 0;
        // Embed before the bytes move into the store. The embedding API
        // rate-limits bursts (a 400-work import is one), so a failure here
        // doesn't fail the work: `ShopImportEmbed` retries later, paced,
        // from the stored copy.
        let mut embed_later = false;
        if is_primary && deps.embedder.enabled() {
            let (emime, ebytes) = embed_copy(mime, &got.bytes);
            match deps.embedder.embed_image_from_bytes(emime, &ebytes).await {
                Ok(v) => {
                    crate::artwork_embeddings::write(
                        &deps.pool,
                        artwork_id,
                        deps.embedder.model_name(),
                        deps.embedder.model_version(),
                        &v,
                    )
                    .await?;
                }
                Err(e) => {
                    tracing::info!(%artwork_id, error = %e, "shop import: embedding deferred");
                    embed_later = true;
                }
            }
        }
        deps.object_store.put(&key, got.bytes, mime).await?;
        deps.object_store
            .set_retention(&key, Retention::Attached)
            .await?;
        let image_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO artwork_images (artwork_id, s3_key, width, height, is_primary, display_order)
            VALUES ($1, $2, $3, $4, $5, $6)
            RETURNING id
            "#,
        )
        .bind(artwork_id)
        .bind(&key)
        .bind(wh.map(|(w, _)| w as i32))
        .bind(wh.map(|(_, h)| h as i32))
        .bind(is_primary)
        .bind(i as i32)
        .fetch_one(&deps.pool)
        .await?;
        deps.jobs
            .enqueue(
                JobEvent::ArtworkImageModerate {
                    artwork_image_id: image_id,
                },
                EnqueueOpts {
                    idempotency_key: Some(format!("moderate:artwork_image:{image_id}")),
                    ..Default::default()
                },
            )
            .await?;
        if embed_later {
            enqueue_embed(deps, artwork_id, 0).await?;
        }
        if is_primary {
            if let Some(sizes) = sizes_cm {
                if let Some((w, h, d)) = orient_sizes(sizes, wh) {
                    let mut dims = serde_json::json!({"unit": "cm", "width": w, "height": h});
                    if let Some(d) = d {
                        dims["depth"] = serde_json::json!(d);
                    }
                    sqlx::query("UPDATE artworks SET dimensions = $2 WHERE id = $1")
                        .bind(artwork_id)
                        .bind(dims)
                        .execute(&deps.pool)
                        .await?;
                }
            }
        }
        attached += 1;
    }
    if attached == 0 {
        anyhow::bail!(last_err.unwrap_or_else(|| "no usable images".into()));
    }
    Ok(())
}

/// Give up on a work's embedding after this many paced retries; it then
/// just doesn't show up in "similar works" until a re-import.
const EMBED_MAX_ATTEMPTS: u32 = 8;

async fn enqueue_embed(deps: &JobsDeps, artwork_id: Uuid, attempt: u32) -> anyhow::Result<()> {
    // Spread retries out so a burst of deferred works doesn't hit the
    // rate limit together again: 1–5 minutes, growing with each attempt,
    // capped at SQS's 15-minute maximum.
    let jitter = (artwork_id.as_u128() % 240) as u32;
    let delay = ((60 + jitter) * (attempt + 1)).min(900);
    deps.jobs
        .enqueue(
            JobEvent::ShopImportEmbed {
                artwork_id,
                attempt,
            },
            EnqueueOpts {
                delay_seconds: Some(delay),
                ..Default::default()
            },
        )
        .await?;
    Ok(())
}

/// `ShopImportEmbed`: embed an imported work's primary image from the
/// stored copy, re-enqueueing itself (paced) while the API says no.
pub async fn embed(deps: &JobsDeps, artwork_id: Uuid, attempt: u32) -> anyhow::Result<()> {
    if !deps.embedder.enabled() {
        return Ok(());
    }
    let key: Option<String> = sqlx::query_scalar(
        r#"
        SELECT ai.s3_key
          FROM artwork_images ai
          JOIN artworks a ON a.id = ai.artwork_id
         WHERE ai.artwork_id = $1 AND ai.is_primary AND a.deleted_at IS NULL
           AND NOT EXISTS (
               SELECT 1 FROM artwork_embeddings e
                WHERE e.artwork_id = a.id AND e.model_name = $2 AND e.model_version = $3)
        "#,
    )
    .bind(artwork_id)
    .bind(deps.embedder.model_name())
    .bind(deps.embedder.model_version())
    .fetch_optional(&deps.pool)
    .await?;
    let Some(key) = key else {
        return Ok(()); // gone, or already embedded
    };
    let url = deps.object_store.public_url(&key);
    let got = deps.fetcher.get(&url, IMAGE_MAX_BYTES).await?;
    let Some((mime, _)) = image_type(&got.content_type, &got.bytes) else {
        anyhow::bail!("stored image isn't a JPEG, PNG or WebP");
    };
    let (emime, ebytes) = embed_copy(mime, &got.bytes);
    match deps.embedder.embed_image_from_bytes(emime, &ebytes).await {
        Ok(v) => {
            crate::artwork_embeddings::write(
                &deps.pool,
                artwork_id,
                deps.embedder.model_name(),
                deps.embedder.model_version(),
                &v,
            )
            .await?;
            Ok(())
        }
        Err(e) if attempt + 1 < EMBED_MAX_ATTEMPTS => {
            tracing::info!(%artwork_id, attempt, error = %e, "shop import: embedding retry");
            enqueue_embed(deps, artwork_id, attempt + 1).await
        }
        Err(e) => Err(e.context("embedding kept failing")),
    }
}

/// CLIP looks at 512px anyway, and Jina bills by 512px tile, so embed a
/// copy no bigger than that: a 1600px shop photo is ~16x cheaper this
/// way, which is what keeps a 400-work import under the per-minute
/// token limit. Falls back to the original if it can't be decoded.
const EMBED_MAX_PX: u32 = 512;

fn embed_copy<'a>(
    mime: &'static str,
    bytes: &'a [u8],
) -> (&'static str, std::borrow::Cow<'a, [u8]>) {
    use std::borrow::Cow;
    let Ok(img) = image::load_from_memory(bytes) else {
        return (mime, Cow::Borrowed(bytes));
    };
    if img.width() <= EMBED_MAX_PX && img.height() <= EMBED_MAX_PX {
        return (mime, Cow::Borrowed(bytes));
    }
    let small = img.thumbnail(EMBED_MAX_PX, EMBED_MAX_PX).into_rgb8();
    let mut out = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
    match small.write_with_encoder(enc) {
        Ok(()) => ("image/jpeg", Cow::Owned(out)),
        Err(_) => (mime, Cow::Borrowed(bytes)),
    }
}

/// Trust the bytes over the header: shops sometimes serve JPEGs as
/// `application/octet-stream`.
fn image_type(content_type: &str, bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("image/jpeg", "jpg"))
    } else if bytes.starts_with(b"\x89PNG") {
        Some(("image/png", "png"))
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("image/webp", "webp"))
    } else {
        let _ = content_type;
        None
    }
}

async fn maybe_finish(deps: &JobsDeps, run_id: Uuid) -> anyhow::Result<()> {
    sqlx::query(
        r#"
        UPDATE shop_import_runs r
           SET status = 'done', finished_at = now(), updated_at = now()
         WHERE r.id = $1 AND r.status = 'running'
           AND NOT EXISTS (
               SELECT 1 FROM shop_import_items i WHERE i.run_id = r.id AND i.status = 'pending'
           )
        "#,
    )
    .bind(run_id)
    .execute(&deps.pool)
    .await?;
    Ok(())
}

async fn finish(
    deps: &JobsDeps,
    run_id: Uuid,
    status: &str,
    error: Option<&str>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE shop_import_runs SET status = $2, error = $3, finished_at = now(), updated_at = now() WHERE id = $1",
    )
    .bind(run_id)
    .bind(status)
    .bind(error)
    .execute(&deps.pool)
    .await?;
    Ok(())
}

/// Start a run for a source. Used by the studio import endpoint and
/// the daily kickoff. Returns the run id.
pub async fn start_run(
    pool: &crate::db::Pool,
    jobs: &crate::jobs::JobsBackend,
    source_id: Uuid,
    trigger: &str,
    publish: bool,
) -> anyhow::Result<Uuid> {
    let run_id: Uuid = sqlx::query_scalar(
        "INSERT INTO shop_import_runs (source_id, trigger, publish) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(source_id)
    .bind(trigger)
    .bind(publish)
    .fetch_one(pool)
    .await?;
    jobs.enqueue(
        JobEvent::ShopImportRun { run_id },
        EnqueueOpts {
            idempotency_key: Some(format!("shop_import_run:{run_id}")),
            ..Default::default()
        },
    )
    .await?;
    Ok(run_id)
}

/// `ShopSyncKickoff`: one sync run per shop with sync on, at most one a
/// day each (a run already queued or running today is left alone).
pub async fn sync_kickoff(deps: &JobsDeps) -> anyhow::Result<()> {
    let sources: Vec<(Uuid, bool)> = sqlx::query_as(
        r#"
        SELECT s.id, s.publish_new
          FROM shop_sources s
          JOIN artists ar ON ar.id = s.artist_id
         WHERE s.deleted_at IS NULL AND s.sync_enabled AND ar.deleted_at IS NULL
           AND NOT EXISTS (
               SELECT 1 FROM shop_import_runs r
                WHERE r.source_id = s.id
                  AND (r.status = 'queued'
                       OR (r.status = 'running' AND r.started_at > now() - interval '30 minutes')
                       OR r.created_at > now() - interval '20 hours')
           )
        "#,
    )
    .fetch_all(&deps.pool)
    .await?;
    for (source_id, publish_new) in sources {
        start_run(&deps.pool, &deps.jobs, source_id, "sync", publish_new).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(price: Option<i64>, avail: &str, status: &str) -> ExistingRow {
        ExistingRow {
            id: Uuid::nil(),
            price_cents: price,
            currency: "GBP".into(),
            availability: avail.into(),
            external_url: None,
            status: status.into(),
            shop_price_cents: Some(50000),
            shop_currency: Some("GBP".into()),
            shop_availability: Some("available".into()),
            shop_archived_from: None,
            deleted: false,
            removed: false,
            sold_on_wander: false,
            no_dims: false,
            has_image: true,
        }
    }

    #[test]
    fn untouched_works_follow_the_shop() {
        let e = row(Some(50000), "available", "published");
        let s = sync_fields(&e, Some(60000), "GBP", "sold");
        assert_eq!(
            (s.price_cents, s.availability, s.status),
            (Some(60000), "sold", "published")
        );
    }

    #[test]
    fn owner_edits_and_wander_sales_win() {
        // Price changed in the studio: the shop's new price doesn't apply,
        // but its sold status still does.
        let e = row(Some(45000), "available", "published");
        let s = sync_fields(&e, Some(60000), "GBP", "sold");
        assert_eq!((s.price_cents, s.availability), (Some(45000), "sold"));
        // Sold through Wander, still listed in the shop: stays sold.
        let mut e = row(Some(50000), "sold", "published");
        e.sold_on_wander = true;
        e.shop_availability = Some("sold".into());
        assert_eq!(
            sync_fields(&e, Some(50000), "GBP", "available").availability,
            "sold"
        );
        // Marked sold by hand in Wander: stays sold too.
        let e = row(Some(50000), "sold", "published");
        assert_eq!(
            sync_fields(&e, Some(50000), "GBP", "available").availability,
            "sold"
        );
        // Nothing recorded yet (imported before 0044): the shop wins.
        let mut e = row(Some(45000), "sold", "published");
        e.shop_currency = None;
        let s = sync_fields(&e, Some(60000), "GBP", "available");
        assert_eq!((s.price_cents, s.availability), (Some(60000), "available"));
    }

    #[test]
    fn relisted_works_come_back_but_owner_archives_stay() {
        let mut e = row(Some(50000), "available", "archived");
        e.shop_archived_from = Some("published".into());
        assert_eq!(
            sync_fields(&e, Some(50000), "GBP", "available").status,
            "published"
        );
        let e = row(Some(50000), "available", "archived");
        assert_eq!(
            sync_fields(&e, Some(50000), "GBP", "available").status,
            "archived"
        );
    }

    #[test]
    fn embed_copy_shrinks_big_pictures_and_keeps_small_ones() {
        let mut big = Vec::new();
        image::RgbImage::from_pixel(1600, 1200, image::Rgb([200, 80, 40]))
            .write_to(&mut std::io::Cursor::new(&mut big), image::ImageFormat::Png)
            .unwrap();
        let (mime, out) = embed_copy("image/png", &big);
        assert_eq!(mime, "image/jpeg");
        let small = image::load_from_memory(&out).unwrap();
        assert_eq!((small.width(), small.height()), (512, 384));

        let tiny = [0xFF, 0xD8, 0xFF, 0xE0];
        let (mime, out) = embed_copy("image/jpeg", &tiny);
        assert_eq!((mime, &*out), ("image/jpeg", &tiny[..]));
    }
}
