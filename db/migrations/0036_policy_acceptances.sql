-- 0036_policy_acceptances.sql — T-093
--
-- Which version of which policy each account agreed to, and when.
-- Terms are only enforceable if we can show a person accepted them;
-- this is that record. Append-only: a new terms version adds rows, it
-- never rewrites old ones.
--
-- Policies (validated by the API against `core::policies`):
--   - 'terms'         — Terms of use. Accepted by ticking the box when an
--                       artist completes onboarding or claims a preview page.
--   - 'seller_terms'  — Seller agreement. Accepted before Stripe Connect
--                       onboarding (selling through Wander's checkout).
-- `version` is the policy's date string (e.g. '2026-11-27').
--
-- Prod: apply manually via psql BEFORE deploying the api that reads it.

CREATE TABLE policy_acceptances (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     uuid NOT NULL REFERENCES users(id),
    policy      text NOT NULL CHECK (policy IN ('terms', 'seller_terms')),
    version     text NOT NULL,
    context     jsonb,              -- IP, user-agent at acceptance
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (user_id, policy, version)
);
