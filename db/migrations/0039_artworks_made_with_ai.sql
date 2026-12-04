-- 0039_artworks_made_with_ai.sql — T-093
--
-- AI disclosure. Wander allows AI-generated or AI-assisted work but it
-- must be labelled (content policy, decisions.md 2026-11-27). Artists
-- tick "Made with AI" in the studio; the artwork page shows the label.
-- Default false: every existing artwork is presumed not AI-made, and
-- undisclosed AI work is reportable (content_reports.reason
-- 'ai_undisclosed').
--
-- Prod: apply manually via psql BEFORE deploying the api that reads it.

ALTER TABLE artworks
    ADD COLUMN made_with_ai boolean NOT NULL DEFAULT false;
