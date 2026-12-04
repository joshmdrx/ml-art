-- 0035_content_reports.sql — T-093
--
-- "Report this" queue for artist pages and artworks. Anyone can file a
-- report (signed in or not); admins triage it on /admin/reports. This is
-- the reporting + complaints mechanism the Online Safety Act expects of a
-- user-to-user service, and the notice channel for copyright takedowns
-- (acting on notice is what keeps the hosting defence). See
-- the /content-policy page and decisions.md 2026-11-27.
--
-- `target_id` is deliberately not a foreign key: it points at an
-- `artists` or `artworks` row depending on `target_kind`, and a report
-- must survive the target being deleted (it's the record of why).
--
-- Copyright / impersonation / not-their-work reports carry the
-- reporter's name + email and a good-faith statement (enforced by the
-- API, not here, so the rule can change without a migration).
--
-- Prod: apply manually via psql BEFORE deploying the api that reads it.

CREATE TABLE content_reports (
    id                    uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    target_kind           text NOT NULL CHECK (target_kind IN ('artist', 'artwork')),
    target_id             uuid NOT NULL,
    reason                text NOT NULL CHECK (reason IN (
                              'copyright', 'not_their_work', 'impersonation',
                              'ai_undisclosed', 'illegal', 'offensive', 'other')),
    details               text NOT NULL,
    reporter_name         text,
    reporter_email        text,
    reporter_user_id      uuid REFERENCES users(id),
    good_faith_confirmed  boolean NOT NULL DEFAULT false,
    status                text NOT NULL DEFAULT 'open'
                              CHECK (status IN ('open', 'actioned', 'dismissed')),
    resolution_note       text,
    resolved_by           uuid REFERENCES users(id),
    resolved_at           timestamptz,
    context               jsonb,        -- IP, user-agent: abuse triage only
    created_at            timestamptz NOT NULL DEFAULT now(),
    updated_at            timestamptz NOT NULL DEFAULT now()
);

-- The admin queue reads open reports oldest-first (FIFO) and the
-- resolved tabs newest-first.
CREATE INDEX content_reports_status_created_idx ON content_reports (status, created_at);
CREATE INDEX content_reports_target_idx ON content_reports (target_kind, target_id);
