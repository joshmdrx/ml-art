-- 0043_artworks_shop_source.sql — T-095
--
-- Which shop product an artwork was imported from. Lets a re-import or
-- the daily sync update the same artwork instead of adding a copy, and
-- lets the studio say "from your shop". Both NULL for works added by
-- hand.
--
-- The sync only ever rewrites price, currency, availability and the
-- shop link on these rows; titles, descriptions, media and sizes are
-- the owner's to edit once imported.
--
-- Prod: apply manually via psql BEFORE deploying the api that reads it.

ALTER TABLE artworks
    ADD COLUMN shop_source_id uuid REFERENCES shop_sources(id),
    ADD COLUMN shop_product_id text;

CREATE UNIQUE INDEX artworks_shop_product_uniq
    ON artworks (shop_source_id, shop_product_id)
    WHERE shop_source_id IS NOT NULL AND deleted_at IS NULL;
