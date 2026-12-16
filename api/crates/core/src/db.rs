//! Postgres connection pool.

use sqlx::postgres::{PgPool, PgPoolOptions};
use std::time::Duration;

pub type Pool = PgPool;

/// Build the pool without connecting; the first query opens a
/// connection. Errors only on a malformed URL. Kept `async` so the
/// callers' `.await?` is unchanged.
pub async fn make_pool(database_url: &str) -> Result<Pool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(8)
        .min_connections(0)
        // T-094 — 12s, not 5s: with the lazy pool the first query after
        // Neon scales to zero waits for the compute to wake, and wakes
        // over 5s turned into 500s (3 in the week to 2026-12-13). Stays
        // under the web Lambda's 20s timeout and API Gateway's 29s.
        .acquire_timeout(Duration::from_secs(12))
        .idle_timeout(Some(Duration::from_secs(60)))
        // Lambdas can sit warm with idle connections; Neon scales to zero,
        // so we want to release connections after a minute of idle.
        //
        // T-094 — lazy: no connection until the first query. An eager
        // connect at Lambda init woke Neon on every cold start (and on
        // keep-warm pings) even for requests that never touch the DB,
        // and put the Neon wake-up on the init path of every page load.
        .connect_lazy(database_url)
}
