-- 0044_artworks_shop_snapshot.sql — T-095
--
-- What the shop last said about an imported work, so the daily sync can
-- tell the owner's edits from the shop's:
--
--   - price/currency/availability are only overwritten while Wander still
--     shows what the shop last said; a price changed in the studio, or a
--     work sold through Wander, stays as it is.
--   - `shop_archived_from` is set when the sync archives a work whose
--     listing left the shop (to the status it had), so the work comes back
--     as it was if the listing returns. Cleared when the owner sets a
--     status themselves; a work they archived stays archived.
--
-- Existing imported rows start from their current values.
--
-- Prod: apply manually via psql BEFORE deploying the jobs/api that use it.

ALTER TABLE artworks
    ADD COLUMN shop_price_cents bigint,
    ADD COLUMN shop_currency text,
    ADD COLUMN shop_availability text,
    ADD COLUMN shop_archived_from text
        CHECK (shop_archived_from IN ('draft', 'published'));

UPDATE artworks
   SET shop_price_cents = price_cents,
       shop_currency = currency,
       shop_availability = availability
 WHERE shop_source_id IS NOT NULL;
