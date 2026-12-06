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
        .acquire_timeout(Duration::from_secs(5))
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
