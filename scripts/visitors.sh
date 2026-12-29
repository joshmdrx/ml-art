#!/usr/bin/env bash
#
# T-097 — how many people actually visited. Read-only.
#
# Counts browser-reported `page_viewed` events (web/src/components/
# PageViewTracker.tsx): sent only after a page has been visible for a
# few seconds, so crawlers and most scrapers never appear. A visitor is
# a distinct anon_id cookie (or signed-in user). Use these numbers, not
# the server-side `artwork_viewed` / `artist_viewed` counts, which
# include every bot render.
#
# Usage:
#   AWS_PROFILE=ml-art-keys scripts/visitors.sh        # last 14 days
#   AWS_PROFILE=ml-art-keys scripts/visitors.sh 30     # last 30 days

set -euo pipefail

DAYS="${1:-14}"
[[ "$DAYS" =~ ^[0-9]+$ ]] || { echo "✘ days must be a number" >&2; exit 1; }

PROFILE="${AWS_PROFILE:-ml-art}"
REGION="${AWS_REGION:-us-east-1}"
DATABASE_URL="${DATABASE_URL:-$(aws --profile "$PROFILE" --region "$REGION" ssm get-parameter \
  --name /ml-art-prod/database_url --with-decryption \
  --query 'Parameter.Value' --output text)}"

PGOPTIONS='-c default_transaction_read_only=on' psql "$DATABASE_URL" -X -q -P pager=off \
  -v days="$DAYS" <<'SQL'
\echo
\echo Visitors per day (browser-reported page views)
SELECT occurred_at::date AS day,
       count(DISTINCT coalesce(user_id, anonymous_id)) AS visitors,
       count(DISTINCT user_id) AS signed_in,
       count(*) AS page_views
FROM events
WHERE event_name = 'page_viewed'
  AND occurred_at > now() - make_interval(days => :days)
GROUP BY 1 ORDER BY 1 DESC;

\echo Top pages
SELECT properties->>'path' AS path,
       count(*) AS views,
       count(DISTINCT coalesce(user_id, anonymous_id)) AS visitors
FROM events
WHERE event_name = 'page_viewed'
  AND occurred_at > now() - make_interval(days => :days)
GROUP BY 1 ORDER BY 2 DESC LIMIT 15;

\echo Returning visitors (seen on 2+ days)
SELECT count(*) AS returning_visitors FROM (
  SELECT coalesce(user_id, anonymous_id) AS v
  FROM events
  WHERE event_name = 'page_viewed'
    AND occurred_at > now() - make_interval(days => :days)
  GROUP BY 1
  HAVING count(DISTINCT occurred_at::date) >= 2
) r;
SQL
