//! Shared core for the ml-art API.
//!
//! Every route-group binary depends on this crate. Things that live here:
//!
//! - `config`   — env loading, single source of truth for `Config`
//! - `db`       — sqlx Postgres pool factory + connection helpers
//! - `auth`     — Clerk JWT verification + anonymous-cookie handling
//! - `embedder` — Jina HTTP client + Postgres-backed text-query cache
//! - `error`    — `ApiError` + RFC 7807 problem+json conversion
//! - `models`   — shared domain types serialised over the wire

pub mod admin;
pub mod artist_ids;
pub mod artwork_embeddings;
pub mod auth;
pub mod config;
pub mod cursor;
pub mod db;
pub mod drafts;
pub mod emails;
pub mod embedder;
pub mod error;
pub mod events;
pub mod fx;
pub mod geocoding;
pub mod images;
pub mod jobs;
pub mod location_search;
pub mod media;
pub mod middleware;
pub mod models;
pub mod moderation;
pub mod modifiers;
pub mod notifications;
pub mod object_store;
pub mod policies;
pub mod preview_token;
pub mod reply_address;
pub mod safe_fetch;
pub mod shop_import;
pub mod stripe;
pub mod telemetry;
pub mod user_profile;
pub mod validation;
