-- 0041_shop_sources.sql — T-095
--
-- A page's online shop, imported from and (optionally) kept in sync.
-- One live source per page for now. `platform` is what the importer
-- detected; `feed_url` is the public product feed it reads (Big Cartel
-- `/products.json`, Shopify `/products.json`, WooCommerce Store API).
--
-- `sync_enabled`: the daily `ShopSyncKickoff` re-imports this shop —
-- prices and sold status follow the shop, new products are added,
-- products gone from the shop are archived. `publish_new`: whether
-- works the sync adds go live straight away or land as drafts.
--
-- `rights_confirmed_*`: who ticked "this is my shop, or I have the
-- shop's permission", and when. Required before any import.
--
-- Prod: apply manually via psql BEFORE deploying the api that reads it.

CREATE TABLE shop_sources (
    id                      uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    artist_id               uuid NOT NULL REFERENCES artists(id),
    platform                text NOT NULL
        CHECK (platform IN ('bigcartel', 'shopify', 'woocommerce')),
    shop_url                text NOT NULL,
    feed_url                text NOT NULL,
    currency                text NOT NULL DEFAULT 'GBP',
    sync_enabled            boolean NOT NULL DEFAULT false,
    publish_new             boolean NOT NULL DEFAULT false,
    rights_confirmed_by     uuid REFERENCES users(id),
    rights_confirmed_at     timestamptz NOT NULL,
    last_synced_at          timestamptz,
    created_at              timestamptz NOT NULL DEFAULT now(),
    updated_at              timestamptz NOT NULL DEFAULT now(),
    deleted_at              timestamptz
);

CREATE UNIQUE INDEX shop_sources_one_live_per_artist
    ON shop_sources (artist_id) WHERE deleted_at IS NULL;
CREATE INDEX shop_sources_sync_idx
    ON shop_sources (sync_enabled) WHERE deleted_at IS NULL;
