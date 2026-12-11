-- 0045_artists_creator_order.sql — T-096
--
-- A gallery page lists the artists it shows as filter buttons. By default
-- they're ordered by how many works each has; `creator_order` lets the
-- owner put them in their own order. Holds `artworks.creator_name`
-- values; names not in it follow, by number of works.

ALTER TABLE artists ADD COLUMN creator_order text[] NOT NULL DEFAULT '{}';
