-- 0037_users_suspended.sql — T-093
--
-- Admin account suspension. A suspended account still signs in through
-- Clerk, but every authenticated API call answers 403 (see
-- `core::auth::authenticate`), so it can't upload, message, buy or edit.
-- Suspending also pauses the account's artist page if it has one.
-- NULL = not suspended. The reason is shown to admins only.
--
-- Prod: apply manually via psql BEFORE deploying the api that reads it.

ALTER TABLE users
    ADD COLUMN suspended_at timestamptz,
    ADD COLUMN suspended_reason text;
