-- 0042_shop_import_runs.sql — T-095
--
-- One row per import (manual from the studio, or the daily sync), and
-- one row per product in it. The run job (`ShopImportRun`) reads the
-- feed and writes the items; each item is its own job
-- (`ShopImportItem`) so one slow image never times out the rest, and a
-- retry only redoes the products that failed.
--
-- `payload` is the normalised product (core::shop_import::Product) so a
-- retried item doesn't re-read the feed.
--
-- Prod: apply manually via psql BEFORE deploying the api that reads it.

CREATE TABLE shop_import_runs (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source_id       uuid NOT NULL REFERENCES shop_sources(id),
    trigger         text NOT NULL CHECK (trigger IN ('manual', 'sync')),
    publish         boolean NOT NULL DEFAULT false,
    status          text NOT NULL DEFAULT 'queued'
        CHECK (status IN ('queued', 'running', 'done', 'failed')),
    total           integer NOT NULL DEFAULT 0,
    error           text,
    started_at      timestamptz,
    finished_at     timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX shop_import_runs_source_idx ON shop_import_runs (source_id, created_at DESC);

CREATE TABLE shop_import_items (
    id                  uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    run_id              uuid NOT NULL REFERENCES shop_import_runs(id),
    source_product_id   text NOT NULL,
    payload             jsonb NOT NULL,
    status              text NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'created', 'updated', 'unchanged', 'skipped', 'failed')),
    artwork_id          uuid REFERENCES artworks(id),
    error               text,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    UNIQUE (run_id, source_product_id)
);

CREATE INDEX shop_import_items_run_status_idx ON shop_import_items (run_id, status);
