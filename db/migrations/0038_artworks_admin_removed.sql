-- 0038_artworks_admin_removed.sql — T-093
--
-- Admin removal of a single artwork (copyright notice, not the artist's
-- work, policy breach). Removal archives the artwork — `archived` is
-- already excluded from every public surface — and stamps these
-- columns, which lock it: the studio refuses to republish or edit a
-- removed artwork until an admin restores it.
--
-- Prod: apply manually via psql BEFORE deploying the api that reads it.

ALTER TABLE artworks
    ADD COLUMN removed_by_admin_at timestamptz,
    ADD COLUMN removed_reason text;
