/**
 * Typed client for the Rust API.
 *
 * Mirrors `api/crates/core/src/models.rs`. When that file changes, update
 * here. (We'll move to `ts-rs` codegen later — for v0 hand-written is fine.)
 */

import type { MediumCategory } from "@/lib/medium";
export type { MediumCategory };

export type Availability = "available" | "sold" | "not_for_sale" | "inquire";

export type SortOrder =
  | "relevance"
  | "newest"
  | "price_asc"
  | "price_desc"
  | "nearest";

export interface ArtworkSummary {
  id: string;
  title: string | null;
  /** Stable artist id. Powers the "Where to see them" map view: the
   * search page collects the distinct artist ids from a grid result
   * and passes them to /v1/search/map?artist_ids=… so the map mirrors
   * the grid without re-running the embedding. */
  artist_id: string;
  artist_name: string;
  artist_slug: string;
  /** T-095 — who made it, when the page is a gallery's. Null on an
   * artist's own page. */
  creator_name?: string | null;
  primary_image_url: string | null;
  price_cents: number | null;
  currency: string;
  availability: Availability;
}

export interface Paginated<T> {
  items: T[];
  next_cursor: string | null;
}

export interface ArtistFull {
  id: string;
  slug: string;
  display_name: string;
  bio: string | null;
  artist_statement: string | null;
  location: string | null;
  city: string | null;
  country: string | null;
  lat: number | null;
  lng: number | null;
  website_url: string | null;
  socials: Record<string, string>;
  commissioning_preferences: unknown;
  representative_image_urls: string[];
  /** T-083 — admin preview. Always "active" for non-admin callers
   * (they can't see non-active artists). Admins see the true status
   * so the web layer can render an "Admin view" banner. */
  status: "pending" | "active" | "paused" | "rejected";
  /** T-085 — "individual" (default) or "gallery". Drives the
   * "Gallery" chip on the profile header. */
  entity_type: "individual" | "gallery";
}

export interface ArtistDetail {
  artist: ArtistFull;
  artworks: Paginated<ArtworkSummary>;
  /** Public locations — only rows where the geocode has landed
   * (`lat`/`lng` are guaranteed non-null on this surface; the API
   * filters out pre-geocode rows). Empty list when the artist has none.
   * Optional on the type so callers don't crash when an older API
   * build (pre-T-038) omits the field. T-038. */
  locations?: PublicArtistLocation[];
  /** T-052 — true when the request carried valid auth AND that user
   * follows this artist. False/missing on signed-out responses and
   * older API builds. */
  is_following?: boolean;
  /** T-052 — total follower count regardless of caller. */
  follower_count?: number;
  /** T-095 — every work on the page (`artworks` is the first page). */
  artwork_count?: number;
  /** T-095 — gallery pages: credited artists, most works first. */
  creators?: CreatorCount[];
}

/** T-095 — one artist on a gallery's page and how many works they have there. */
export interface CreatorCount {
  name: string;
  count: number;
}

/** T-095 — options for the next page of a profile's works. */
export interface WorksPageOptions {
  cursor?: string | null;
  /** Only works credited to this artist. */
  creator?: string | null;
}

function worksQuery({ cursor, creator }: WorksPageOptions): string {
  const q = new URLSearchParams();
  if (cursor) q.set("cursor", cursor);
  if (creator) q.set("creator", creator);
  const s = q.toString();
  return s ? `?${s}` : "";
}

/** T-095 — `GET /v1/artists/:slug/artworks`: more of a profile's works. */
export async function getArtistWorks(
  slug: string,
  opts: WorksPageOptions,
): Promise<Paginated<ArtworkSummary>> {
  const res = await apiFetch(
    `/v1/artists/${encodeURIComponent(slug)}/artworks${worksQuery(opts)}`,
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`artist works ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as Paginated<ArtworkSummary>;
}

/** T-095 — `GET /v1/preview/:token/artworks`: more of a draft's works. */
export async function getDraftPreviewWorks(
  token: string,
  opts: WorksPageOptions,
): Promise<Paginated<ArtworkSummary>> {
  const res = await apiFetch(
    `/v1/preview/${encodeURIComponent(token)}/artworks${worksQuery(opts)}`,
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`preview works ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as Paginated<ArtworkSummary>;
}

/** T-052 — one row in `GET /v1/me/follows`. */
export interface FollowedArtist {
  slug: string;
  display_name: string;
  city: string | null;
  country: string | null;
  primary_image_url: string | null;
  followed_at: string;
}

/** Lighter mirror of `StudioLocation` for public surfaces — same wire
 * shape, but lat/lng are guaranteed non-null by the API. */
export interface PublicArtistLocation {
  id: string;
  kind: "gallery" | "studio";
  name: string;
  address: string;
  city: string | null;
  country: string | null;
  lat: number;
  lng: number;
  website_url: string | null;
  display_order: number;
}

/** A pin returned by `/v1/search/map` (T-038 G5). One row per
 * `artist_locations` row matching the active filters, with a small
 * artist + thumb payload baked in for the popover. */
export interface MapPin {
  location_id: string;
  lat: number;
  lng: number;
  name: string;
  kind: "gallery" | "studio";
  city: string | null;
  country: string | null;
  artist: {
    slug: string;
    display_name: string;
    primary_image_url: string | null;
  };
}

/** A city pivot returned by `/v1/search/map/cities` (T-042). Powers
 * the city-pill strip on `/search?map=1`. `west/south/east/north` is
 * the tight bbox of every pin in that city — degenerate to a point
 * when there's only one pin, expands as more land. */
export interface CityPivot {
  city: string;
  country: string | null;
  count: number;
  center_lat: number;
  center_lng: number;
  west: number;
  south: number;
  east: number;
  north: number;
}

/** Params for `/v1/search/map`. Subset of `SearchParams` — only the
 * filters that make sense for picking *where to go* (vs ranking
 * artworks). See `api-search::search_map` for the rationale. */
export interface MapSearchParams {
  q?: string;
  medium?: string;
  location?: string;
  /** "west,south,east,north" (lng,lat,lng,lat). Mapbox bounds are
   * available as `.toArray().flat().join(',')`. */
  bbox?: string;
  /** Pin down to a single artist by slug (T-041). Set by the
   * "See on map" CTA on `/artists/[slug]`. */
  artist?: string;
  /** "uuid1,uuid2,…" — the "map = view of grid result" path. When
   * set, the map shows venues for exactly these artists. Used by
   * /search?map=1 to keep map + grid consistent: the search page
   * collects ArtworkSummary.artist_id from the grid response and
   * passes them here. */
  artist_ids?: string;
}

export interface Dimensions {
  height?: number;
  width?: number;
  depth?: number;
  unit?: "cm" | "in";
}

export interface ArtworkImage {
  id: string;
  url: string;
  width: number | null;
  height: number | null;
  is_primary: boolean;
  display_order: number;
}

export interface ArtworkArtist {
  id: string;
  slug: string;
  display_name: string;
  location: string | null;
}

export interface ArtworkFull {
  id: string;
  title: string | null;
  description: string | null;
  year_created: number | null;
  /** T-073 — free-text materials description ("Oil on linen"). Display only. */
  medium: string | null;
  /** T-073 — canonical taxonomy code. See `lib/medium.ts` for the list
   * + display formatting. Nullable for legacy + drafted rows. */
  medium_category: MediumCategory | null;
  dimensions: Dimensions | null;
  price_cents: number | null;
  currency: string;
  availability: Availability;
  external_url: string | null;
  published_at: string | null;
  /** M-05 — true iff this artwork can be bought directly right now
   * (available + priced + shippable + artist onboarded to Stripe).
   * Drives the Buy button; the checkout endpoint re-checks server-side. */
  purchasable: boolean;
  /** T-090 — null = one-off original; n = limited edition of n. */
  edition_size: number | null;
  /** T-090 — editions only: copies not yet sold (null for originals). */
  editions_remaining: number | null;
  /** T-093 — the artist disclosed AI was used ("Made with AI" label). */
  made_with_ai: boolean;
  /** T-095 — who made it, when the page is a gallery's. */
  creator_name?: string | null;
  artist: ArtworkArtist;
  images: ArtworkImage[];
}

export interface CollectionSummary {
  id: string;
  name: string;
  description: string | null;
  is_public: boolean;
  share_id: string | null;
  cover_image_urls: string[];
  artwork_count: number;
  updated_at: string;
  /**
   * True iff `listMyCollections` was called with an `artworkId` AND this
   * collection currently contains that artwork. Always `false` on plain
   * list calls. Used by the Save modal to render check-state without an
   * O(N) round of membership queries.
   */
  contains_artwork: boolean;
}

export interface CollectionDetail {
  collection: CollectionSummary;
  artworks: Paginated<ArtworkSummary>;
}

// ─────────────────────────────────────────────────────────────────────────────
// Studio — the authenticated artist's own surface (T-011)
// ─────────────────────────────────────────────────────────────────────────────

/** What `GET /v1/studio/me` returns. Used by the settings + portfolio pages. */
export interface StudioArtist {
  id: string;
  slug: string;
  display_name: string;
  bio: string | null;
  artist_statement: string | null;
  location: string | null;
  city: string | null;
  country: string | null;
  website_url: string | null;
  socials: Record<string, unknown>;
  commissioning_preferences: Record<string, unknown> | null;
  inquiry_preferences: Record<string, unknown>;
  /** `pending`, `active`, `paused`, `rejected`. Self-serve toggle only
   * accepts `active` ↔ `paused`. */
  status: "pending" | "active" | "paused" | "rejected";
  /** T-085 — "individual" (default) or "gallery". Drives copy on
   * public artist page + onboarding. No downstream routing fork. */
  entity_type: "individual" | "gallery";
  created_at: string;
  updated_at: string;
  /** T-052 — number of followers across all signed-in users. Surfaced on
   * the `/studio` dashboard. Server returns `StudioMe` (flattens
   * `StudioArtist` + `follower_count`); from the client's view it's
   * just an extra field on this shape. Defaults to 0 in tests / older
   * builds. */
  follower_count?: number;
  /** T-074 — count of deliverable + unread inquiries for this artist.
   * Drives the unread-badge on the TopNav `Studio` link. Pending-
   * verification inquiries (the buyer hasn't clicked the verify link
   * yet) are NOT included — the artist hasn't been emailed about
   * them. Same defaults-to-0 contract as `follower_count`. */
  unread_inquiry_count?: number;
  /** T-086 — true when an admin is editing an unclaimed draft profile
   * through the studio. Drives the studio "editing a draft" banner. */
  editing_draft?: boolean;
  /** T-096 — the caller has accepted the current terms of use. The
   * studio's "Publish your page" button asks for them only if not. */
  terms_accepted?: boolean;
}

/** Body for `PATCH /v1/studio/settings`. Every field optional; omitting
 * a key means "don't touch." Use `null` to clear a nullable string. */
export interface StudioSettingsPatch {
  bio?: string | null;
  artist_statement?: string | null;
  location?: string | null;
  website_url?: string | null;
  socials?: Record<string, unknown>;
  commissioning_preferences?: Record<string, unknown> | null;
  inquiry_preferences?: Record<string, unknown>;
  status?: "active" | "paused";
}

/** Row in `GET /v1/studio/artworks`. Includes draft status (the public
 * artist endpoint hides drafts; studio surfaces them). */
export interface StudioArtworkSummary {
  id: string;
  title: string | null;
  status: "draft" | "published" | "archived";
  /** T-073 — free-text materials. Display only. */
  medium: string | null;
  /** T-073 — canonical taxonomy code, filterable. See `lib/medium.ts`. */
  medium_category: MediumCategory | null;
  price_cents: number | null;
  currency: string;
  availability: Availability;
  primary_image_url: string | null;
  /** T-058 — current series membership; null means "not in any series".
   *  Lets the series-edit modal pre-check the right artworks in its
   *  membership grid without a second round-trip. */
  series_id: string | null;
  created_at: string;
  updated_at: string;
  published_at: string | null;
}

/** Single artwork w/ images for the edit modal. */
export interface StudioArtworkDetail extends StudioArtworkSummary {
  description: string | null;
  year_created: number | null;
  dimensions: Dimensions | null;
  external_url: string | null;
  images: StudioImage[];
  /** M-05 — packed shipping weight; required before the Buy button shows. */
  weight_grams: number | null;
  /** M-05 — ISO alpha-2; UK-only ("GB") for v1. */
  ships_from_country: string | null;
  /** T-090 — null = one-off original; n = limited edition of n. */
  edition_size: number | null;
  /** T-090 — copies the artist sold outside Wander. */
  editions_sold_offline: number;
  /** T-090 — copies sold through Wander (read-only). */
  editions_sold_online: number;
  /** T-093 — AI disclosure. */
  made_with_ai: boolean;
  /** T-093 — Wander removed this work after a report; it's locked. */
  removed_by_admin: boolean;
  /** T-095 — artist credit on a gallery's page. */
  creator_name: string | null;
  /** T-095 — imported from the page's shop. */
  from_shop: boolean;
}

export interface StudioImage {
  id: string;
  s3_key: string;
  url: string;
  width: number | null;
  height: number | null;
  is_primary: boolean;
  display_order: number;
  moderation_status: "pending" | "approved" | "rejected";
  /** Comma-joined labels persisted on rejection (e.g.
   * "Explicit Nudity, Suggestive"). `null` for pending +
   * approved rows. Surfaced in studio so the artist can see why
   * an image is hidden from public surfaces. T-008c. */
  moderation_reason: string | null;
}

/** Body for `POST /v1/studio/artworks`. All optional — the only thing
 * we mint a row for is the `artist_id` derived server-side. */
export interface CreateArtworkBody {
  title?: string;
  description?: string;
  year_created?: number;
  /** T-073 — free-text materials. */
  medium?: string;
  /** T-073 — canonical taxonomy code; one of `MEDIUM_CATEGORIES`. */
  medium_category?: MediumCategory;
  dimensions?: Dimensions;
  price_cents?: number;
  currency?: string;
  availability?: Availability;
  external_url?: string;
  /** T-095 — artist credit on a gallery's page. */
  creator_name?: string;
}

/** A row in `GET /v1/studio/inquiries` (T-011 Phase 4). The artist's
 * inquiry inbox — read-only. `status` is derived from `delivered_at`
 * server-side: `"delivered"` for anything that's been sent to the
 * artist (signed-in inquiries land here immediately; anonymous after
 * the inquirer clicks the verification link), `"pending_verification"`
 * while we're still waiting on the anon round-trip. */
export interface StudioInquiry {
  id: string;
  artwork_id: string;
  artwork_title: string | null;
  artwork_primary_image_url: string | null;
  from_name: string;
  from_email: string;
  message: string;
  budget_range: string | null;
  status: "delivered" | "pending_verification";
  created_at: string;
  delivered_at: string | null;
  /** When the artist last opened this row. `null` ≡ unread. T-011 Phase 4b. */
  read_at: string | null;
  /** Artist's outgoing replies, oldest first. T-011 Phase 4b. */
  replies: StudioInquiryReply[];
}

/** One reply on a `StudioInquiry`. `sent_at` is set by the email
 * handler once Resend confirms the send; null while in-flight.
 * `from_role` distinguishes the artist's studio replies from the
 * inquirer's email-stitched replies (T-054). */
export interface StudioInquiryReply {
  id: string;
  from_role: "artist" | "inquirer";
  message: string;
  created_at: string;
  sent_at: string | null;
}

// Studio locations (T-038 G3) — "Where to see my work" CRUD.

/** A row in `GET /v1/studio/locations`. Mirrors the public `ArtistLocation`
 * but the studio surface includes pre-geocode rows (`lat`/`lng` null),
 * which the public artist profile hides. */
export interface StudioLocation {
  id: string;
  kind: "gallery" | "studio";
  name: string;
  address: string;
  city: string | null;
  country: string | null;
  lat: number | null;
  lng: number | null;
  website_url: string | null;
  display_order: number;
  geocoded_at: string | null;
}

export interface CreateLocationBody {
  kind: "gallery" | "studio";
  name: string;
  address: string;
  website_url?: string;
  display_order?: number;
}

/** PATCH body for `/v1/studio/locations/:id`. Omit a key to leave it
 * alone; pass `null` for `website_url` to clear it. */
export interface PatchLocationBody {
  kind?: "gallery" | "studio";
  name?: string;
  address?: string;
  website_url?: string | null;
  display_order?: number;
}

/** Body for `PATCH /v1/studio/artworks/:id`. `Option<Option<T>>` shape:
 * omit a key to leave it alone; pass `null` to clear a nullable field. */
export interface PatchArtworkBody {
  title?: string | null;
  description?: string | null;
  year_created?: number | null;
  medium?: string | null;
  /** T-073 — `null` clears the column (T-072 patch semantic); omit to
   * leave alone; value sets. */
  medium_category?: MediumCategory | null;
  dimensions?: Dimensions | null;
  price_cents?: number | null;
  currency?: string;
  availability?: Availability;
  external_url?: string | null;
  status?: "draft" | "published" | "archived";
  /** T-058 — series membership for this single artwork. `null` clears,
   * value sets, omitted leaves alone. Must be a series the calling
   * artist owns; otherwise the server returns 400. */
  series_id?: string | null;
  /** M-05 — grams; `null` clears. */
  weight_grams?: number | null;
  /** M-05 — UK-only for v1: "GB" or `null`. */
  ships_from_country?: string | null;
  /** T-090 — `null` = original; 2–10,000 = limited edition. */
  edition_size?: number | null;
  /** T-090 — editions only; copies sold outside Wander. */
  editions_sold_offline?: number;
  /** T-093 — AI disclosure; omitted leaves it alone. */
  made_with_ai?: boolean;
  /** T-095 — artist credit; `null` clears. */
  creator_name?: string | null;
}

export interface SearchParams {
  q?: string;
  medium?: string;
  price_min?: number;
  price_max?: number;
  availability?: Availability;
  location?: string;
  near_lat?: number;
  near_lng?: number;
  near_radius_km?: number;
  sort?: SortOrder;
  limit?: number;
  /** Visual-search anchor — overrides `q`'s text vector for the
   * semantic side. T-010 Phase B. */
  image_upload_id?: string;
  /** Visual-search anchor sourced from an *existing platform artwork*
   * (vs an uploaded image). Server resolves the artwork's embedding
   * directly from `artwork_embeddings` — no upload roundtrip.
   * Precedence: `image_upload_id` > `seed_artwork_id` > `q` text
   * embed. The seed artwork itself is excluded from results. */
  seed_artwork_id?: string;
  /** Comma-separated modifier names (`moodier,warmer,…`). Each
   * shifts the anchor along its δ-vector at α=0.8 server-side.
   * Requires `image_upload_id` *or* `seed_artwork_id`. T-010 Phase C. */
  modifiers?: string;
  /** T-082 — free-form "refine with text" bias. Adds a fourth RRF
   * channel server-side. Only fires when a primary signal (q OR
   * image_upload_id OR seed_artwork_id) is also set; otherwise the
   * server silently drops it. Soft-capped at 500 chars. */
  refine?: string;
  /** Opaque cursor from a prior response's `next_cursor`. T-037. */
  cursor?: string;
}

/** Returned by `GET /v1/modifiers` for the search-page button row. */
export interface SearchModifier {
  name: string;
  label: string;
}

/** Acknowledgement from `POST /v1/uploads/image`. */
export interface UploadAck {
  upload_id: string;
  s3_key: string;
  image_url: string;
}

const API_BASE =
  process.env.NEXT_PUBLIC_API_BASE_URL ?? "http://localhost:9100";

function toQueryString(params: SearchParams): string {
  const usp = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) {
    if (v === undefined || v === null || v === "") continue;
    usp.set(k, String(v));
  }
  const s = usp.toString();
  return s ? `?${s}` : "";
}

/**
 * Server-side fetch helper. Forwards two identity headers to the Rust API
 * when available:
 *
 *   - `X-Anonymous-Id`: the unsigned UUID from the signed `anon_id` cookie
 *     (Next.js verifies the signature; the API gets the bare UUID)
 *   - `Authorization: Bearer <jwt>`: the signed-in user's Clerk session
 *     token, when one exists
 *
 * Both are best-effort: missing credentials are silently fine, the API has
 * extractors that handle "anonymous" and "signed-in" callers separately.
 *
 * Server-only — calling this from a client component throws because
 * `next/headers::cookies()` doesn't work in client contexts.
 */
async function apiFetch(
  path: string,
  init?: RequestInit
): Promise<Response> {
  // Lazy import so this module stays usable from non-Next test environments
  // (Vitest unit tests for the formatters etc.).
  const { cookies, headers: requestHeaders } = await import("next/headers");
  const { auth } = await import("@clerk/nextjs/server");
  const { ANON_COOKIE_NAME, verifyAnonId } = await import("./anonId");

  const headers = new Headers(init?.headers);

  // Anonymous-id header
  try {
    const jar = await cookies();
    const raw = jar.get(ANON_COOKIE_NAME)?.value;
    if (raw) {
      const uuid = await verifyAnonId(raw);
      if (uuid) headers.set("X-Anonymous-Id", uuid);
    }
  } catch {
    // `cookies()` throws outside a request context — that's fine, just
    // skip the header. Happens when this is called from a non-request
    // boundary (e.g. during build prerender).
  }

  // T-097 — the visitor's user-agent + IP. This fetch goes out as
  // `node` from the web Lambda's IP, so without these the API records
  // every event as coming from us (bots and people look identical).
  // Read by `core::events::extract_request_context`.
  try {
    const incoming = await requestHeaders();
    const ua = incoming.get("user-agent");
    if (ua) headers.set("X-Client-User-Agent", ua);
    const ip = incoming.get("x-forwarded-for")?.split(",")[0]?.trim();
    if (ip) headers.set("X-Client-IP", ip);
  } catch {
    // Outside a request context (build prerender) — nothing to forward.
  }

  // Clerk session JWT
  try {
    const { getToken } = await auth();
    const token = await getToken();
    if (token) headers.set("Authorization", `Bearer ${token}`);
  } catch {
    // No Clerk context (build-time, or no session) — skip the header.
  }

  return fetch(`${API_BASE}${path}`, { cache: "no-store", ...init, headers });
}

export async function searchArtworks(
  params: SearchParams,
  init?: RequestInit
): Promise<Paginated<ArtworkSummary>> {
  const res = await apiFetch(`/v1/search${toQueryString(params)}`, init);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`search ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as Paginated<ArtworkSummary>;
}

/** T-042 — fetch the top-cities pivot list for `/search?map=1`'s
 * city-pill strip. Empty array on success-with-no-cities (the
 * cold-start case before any artist has geocoded locations). */
export async function listMapCities(
  filters?: { q?: string; medium?: string; artist_ids?: string[] },
  init?: RequestInit
): Promise<CityPivot[]> {
  // Forward the active filters so the pivot strip mirrors what the
  // map underneath it actually shows. `artist_ids` (when present)
  // wins: it carries the upstream grid's RRF/vector result set, so
  // the strip + map both restrict to those artists.
  const usp = new URLSearchParams();
  if (filters?.q?.trim()) usp.set("q", filters.q.trim());
  if (filters?.medium?.trim()) usp.set("medium", filters.medium.trim());
  if (filters?.artist_ids && filters.artist_ids.length > 0) {
    usp.set("artist_ids", filters.artist_ids.join(","));
  }
  const qs = usp.toString();
  const res = await apiFetch(
    `/v1/search/map/cities${qs ? `?${qs}` : ""}`,
    init
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `search/map/cities ${res.status}: ${text || res.statusText}`
    );
  }
  return (await res.json()) as CityPivot[];
}

/** T-038 G5 — fetch map pins matching the given filters. Returns an
 * empty array (not null) on success-with-no-results so the map page
 * can render its empty state cleanly. */
export async function searchMap(
  params: MapSearchParams,
  init?: RequestInit
): Promise<MapPin[]> {
  const res = await apiFetch(`/v1/search/map${toQueryString(params)}`, init);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`search/map ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as MapPin[];
}

export async function getArtist(
  slug: string,
  init?: RequestInit
): Promise<ArtistDetail | null> {
  const res = await apiFetch(`/v1/artists/${encodeURIComponent(slug)}`, init);
  if (res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`artist ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as ArtistDetail;
}

export interface Neighborhood {
  id: string;
  slug: string;
  name: string;
  description: string | null;
  kind: "curated" | "semantic" | "geographic";
  representative_image_urls: string[];
  artwork_count: number;
  is_featured: boolean;
}

export interface NeighborhoodDetail {
  neighborhood: Neighborhood;
  artworks: Paginated<ArtworkSummary>;
}

/** Subset of `SearchParams` the neighborhood detail endpoint accepts.
 * `location` is intentionally absent — the slug already pins place. */
export interface NeighborhoodFilters {
  medium?: string;
  price_min?: number;
  price_max?: number;
  availability?: string;
}

export async function listNeighborhoods(
  init?: RequestInit
): Promise<Paginated<Neighborhood>> {
  const res = await apiFetch("/v1/neighborhoods", init);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`neighborhoods ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as Paginated<Neighborhood>;
}

export async function getNeighborhood(
  slug: string,
  filters?: NeighborhoodFilters,
  init?: RequestInit
): Promise<NeighborhoodDetail | null> {
  const usp = new URLSearchParams();
  if (filters?.medium) usp.set("medium", filters.medium);
  if (filters?.price_min !== undefined)
    usp.set("price_min", String(filters.price_min));
  if (filters?.price_max !== undefined)
    usp.set("price_max", String(filters.price_max));
  if (filters?.availability) usp.set("availability", filters.availability);
  const qs = usp.toString();
  const path = `/v1/neighborhoods/${encodeURIComponent(slug)}${qs ? `?${qs}` : ""}`;
  const res = await apiFetch(path, init);
  if (res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`neighborhood ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as NeighborhoodDetail;
}

export async function getArtwork(
  id: string,
  init?: RequestInit
): Promise<ArtworkFull | null> {
  const res = await apiFetch(`/v1/artworks/${encodeURIComponent(id)}`, init);
  if (res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`artwork ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as ArtworkFull;
}

export async function getSimilarArtworks(
  id: string,
  opts?: { limit?: number; include_same_artist?: boolean },
  init?: RequestInit
): Promise<Paginated<ArtworkSummary>> {
  const usp = new URLSearchParams();
  if (opts?.limit) usp.set("limit", String(opts.limit));
  if (opts?.include_same_artist)
    usp.set("include_same_artist", String(opts.include_same_artist));
  const qs = usp.toString() ? `?${usp.toString()}` : "";
  const res = await apiFetch(
    `/v1/artworks/${encodeURIComponent(id)}/similar${qs}`,
    init
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`similar ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as Paginated<ArtworkSummary>;
}

// ─────────────────────────────────────────────────────────────────────────────
// Inquiries
// ─────────────────────────────────────────────────────────────────────────────

export interface InquiryAck {
  id: string;
  /** "delivered" | "pending_verification" */
  status: string;
  /** Dev-mode helper. Won't be present in prod. */
  debug_verification_token?: string;
}

export async function submitInquiry(
  artworkId: string,
  input: {
    name: string;
    email?: string;
    message: string;
    budget_range?: string;
  }
): Promise<InquiryAck> {
  const res = await apiFetch(
    `/v1/artworks/${encodeURIComponent(artworkId)}/inquiries`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(input),
    }
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`inquiry ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as InquiryAck;
}

export async function verifyInquiry(
  token: string
): Promise<{ status: string } | null> {
  const res = await apiFetch(
    `/v1/inquiries/verify/${encodeURIComponent(token)}`
  );
  if (res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`verify ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as { status: string };
}

// ─────────────────────────────────────────────────────────────────────────────
// Marketplace — checkout + orders (authed)
// ─────────────────────────────────────────────────────────────────────────────

export interface ShippingAddress {
  name: string;
  line1: string;
  line2?: string;
  city: string;
  postal_code: string;
  /** ISO-3166 alpha-2. */
  country: string;
}

export interface CheckoutResponse {
  /** Stripe hosted-checkout URL to redirect the buyer to. */
  checkout_url: string;
  order_id: string;
}

/** M-04/M-05 — open a Stripe Checkout Session for an artwork. Throws with
 * the API's message on a non-2xx (e.g. artwork not purchasable). */
export async function createCheckout(
  artworkId: string,
  shipping: ShippingAddress
): Promise<CheckoutResponse> {
  const res = await apiFetch(
    `/v1/artworks/${encodeURIComponent(artworkId)}/checkout`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ shipping_address: shipping }),
    }
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    // 400 / 409 are the API refusing *this* checkout for a reason the
    // buyer should read (sold out, last copy on hold, UK-only, already
    // paid). Carry its message; anything else is an unexpected failure.
    if (res.status === 400 || res.status === 409) {
      throw new CheckoutRefusedError(problemDetail(text) ?? "This work can't be bought right now.");
    }
    throw new Error(`checkout ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as CheckoutResponse;
}

/** T-090 — the API declined a checkout with a buyer-facing reason. */
export class CheckoutRefusedError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "CheckoutRefusedError";
  }
}

/** The human part of an API problem+json `detail` ("conflict: Sold out." → "Sold out."). */
function problemDetail(body: string): string | null {
  try {
    const detail = (JSON.parse(body) as { detail?: unknown }).detail;
    if (typeof detail !== "string" || !detail.trim()) return null;
    return detail.replace(/^(conflict|bad request):\s*/i, "");
  } catch {
    return null;
  }
}

export type OrderStatus =
  | "pending"
  | "paid"
  | "shipped"
  | "delivered"
  | "cancelled"
  | "refunded"
  | "disputed";

export interface OrderDetail {
  id: string;
  status: OrderStatus;
  amount_cents_gbp: number;
  currency: string;
  created_at: string;
  shipping_address: ShippingAddress;
  artwork: {
    id: string;
    title: string | null;
    image_url: string | null;
    artist_name: string;
    artist_slug: string;
  };
}

export interface BuyerOrderSummary {
  id: string;
  status: OrderStatus;
  amount_cents_gbp: number;
  created_at: string;
  artwork: {
    id: string;
    title: string | null;
    image_url: string | null;
    artist_name: string;
    artist_slug: string;
  };
}

/** M-11 — the buyer's order history (newest first). `[]` on 401. */
export async function listMyOrders(
  init?: RequestInit
): Promise<BuyerOrderSummary[]> {
  const res = await apiFetch("/v1/me/orders", init);
  if (res.status === 401) return [];
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`my orders ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as BuyerOrderSummary[];
}

/** M-05 — the buyer's own order (confirmation page). `null` on 404
 * (not found, or not the caller's order). */
export async function getOrder(
  id: string,
  init?: RequestInit
): Promise<OrderDetail | null> {
  const res = await apiFetch(`/v1/orders/${encodeURIComponent(id)}`, init);
  if (res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`order ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as OrderDetail;
}

// ─────────────────────────────────────────────────────────────────────────────
// Marketplace — studio (artist-side, authed)
// ─────────────────────────────────────────────────────────────────────────────

export interface PayoutStatus {
  onboarding_started: boolean;
  charges_enabled: boolean;
  payouts_enabled: boolean;
  /**
   * Only while started-but-not-live: true = Stripe still needs details
   * (artist left onboarding early), false = submitted, Stripe reviewing.
   * Null when not checked — use neutral copy.
   */
  details_due: boolean | null;
  /** T-093 — the current seller agreement is on file. */
  seller_terms_accepted: boolean;
}

/** M-06 — the artist's Stripe payout status. `null` on 401 / no artist. */
export async function getPayoutStatus(
  init?: RequestInit
): Promise<PayoutStatus | null> {
  const res = await apiFetch("/v1/studio/stripe/payouts", init);
  if (res.status === 401 || res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`payout status ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as PayoutStatus;
}

/** M-01/M-06 — start (or resume) Stripe Connect onboarding. Returns the
 * hosted-onboarding URL to redirect the artist to. */
export async function getStripeOnboardingLink(
  acceptSellerTermsVersion?: string,
): Promise<{ url: string }> {
  // T-093 — the seller agreement must be on file before Stripe onboarding.
  const res = await apiFetch("/v1/studio/stripe/onboarding-link", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ accept_seller_terms_version: acceptSellerTermsVersion }),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`onboarding ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as { url: string };
}

export interface StudioOrderSummary {
  id: string;
  status: OrderStatus;
  amount_cents_gbp: number;
  commission_cents_gbp: number;
  buyer_name: string | null;
  artwork_title: string | null;
  created_at: string;
}

export interface StudioOrderDetail {
  id: string;
  status: OrderStatus;
  amount_cents_gbp: number;
  commission_cents_gbp: number;
  payout_cents_gbp: number | null;
  created_at: string;
  shipped_at: string | null;
  tracking_carrier: string | null;
  tracking_number: string | null;
  buyer_name: string | null;
  buyer_email: string | null;
  shipping_address: ShippingAddress;
  artwork: { id: string; title: string | null; image_url: string | null };
}

export async function listStudioOrders(
  init?: RequestInit
): Promise<StudioOrderSummary[]> {
  const res = await apiFetch("/v1/studio/orders", init);
  if (res.status === 401 || res.status === 404) return [];
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio orders ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as StudioOrderSummary[];
}

export async function getStudioOrder(
  id: string,
  init?: RequestInit
): Promise<StudioOrderDetail | null> {
  const res = await apiFetch(
    `/v1/studio/orders/${encodeURIComponent(id)}`,
    init
  );
  if (res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio order ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as StudioOrderDetail;
}

/** M-06 — mark a paid order shipped with carrier + tracking. Throws with
 * the API message on a non-2xx (e.g. 409 if not in `paid`). */
export async function markOrderShipped(
  id: string,
  carrier: string,
  trackingNumber: string
): Promise<{ status: string }> {
  const res = await apiFetch(
    `/v1/studio/orders/${encodeURIComponent(id)}/ship`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ carrier, tracking_number: trackingNumber }),
    }
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`ship ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as { status: string };
}

// ─────────────────────────────────────────────────────────────────────────────
// Marketplace — admin (M-08)
// ─────────────────────────────────────────────────────────────────────────────

export interface AdminOrderSummary {
  id: string;
  status: OrderStatus;
  amount_cents_gbp: number;
  commission_cents_gbp: number;
  buyer_name: string | null;
  artist_name: string;
  artwork_title: string | null;
  created_at: string;
}

export interface AdminOrderDetail {
  id: string;
  status: OrderStatus;
  amount_cents_gbp: number;
  commission_cents_gbp: number;
  payout_cents_gbp: number | null;
  /** Null until the charge settles and `charge.updated` backfills it. */
  stripe_fee_cents_gbp: number | null;
  stripe_payment_intent_id: string | null;
  /** Test- or live-mode dashboard link, chosen by the API's key. */
  stripe_dashboard_url: string | null;
  refund_reason: string | null;
  tracking_carrier: string | null;
  tracking_number: string | null;
  created_at: string;
  shipping_address: ShippingAddress;
  buyer_name: string | null;
  buyer_email: string | null;
  artist_name: string;
  artwork: { id: string; title: string | null; image_url: string | null };
}

export async function listAdminOrders(
  status?: string,
  init?: RequestInit
): Promise<AdminOrderSummary[]> {
  const qs = status ? `?status=${encodeURIComponent(status)}` : "";
  const res = await apiFetch(`/v1/admin/orders${qs}`, init);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`admin orders ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as AdminOrderSummary[];
}

export async function getAdminOrder(
  id: string,
  init?: RequestInit
): Promise<AdminOrderDetail | null> {
  const res = await apiFetch(`/v1/admin/orders/${encodeURIComponent(id)}`, init);
  if (res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`admin order ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as AdminOrderDetail;
}

/** M-08 — fire an admin refund. Throws with the API message on non-2xx
 * (e.g. 409 if the order isn't refundable). */
export async function refundOrder(
  id: string,
  reason: string
): Promise<{ refund_id: string; status: string }> {
  const res = await apiFetch(
    `/v1/admin/orders/${encodeURIComponent(id)}/refund`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ reason }),
    }
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`refund ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as { refund_id: string; status: string };
}

// ─────────────────────────────────────────────────────────────────────────────
// Collections (authed)
// ─────────────────────────────────────────────────────────────────────────────

export async function listMyCollections(
  opts?: { artworkId?: string; init?: RequestInit }
): Promise<Paginated<CollectionSummary>> {
  // When the caller passes `artworkId`, each returned summary's
  // `contains_artwork` reflects current membership. Used by the Save
  // modal to render check-state in one round-trip.
  const path = opts?.artworkId
    ? `/v1/me/collections?artwork_id=${encodeURIComponent(opts.artworkId)}`
    : "/v1/me/collections";
  const res = await apiFetch(path, opts?.init);
  if (res.status === 401) {
    return { items: [], next_cursor: null };
  }
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`collections ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as Paginated<CollectionSummary>;
}

export async function getCollection(
  id: string,
  init?: RequestInit
): Promise<CollectionDetail | null> {
  const res = await apiFetch(
    `/v1/me/collections/${encodeURIComponent(id)}`,
    init
  );
  if (res.status === 404 || res.status === 401) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`collection ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as CollectionDetail;
}

// ─────────────────────────────────────────────────────────────────────────────
// T-052 — Follow graph
// ─────────────────────────────────────────────────────────────────────────────

/** Idempotent — double POST stays 204. 404 if the artist doesn't exist
 *  or has been soft-deleted. */
export async function followArtist(artistId: string): Promise<void> {
  const res = await apiFetch(`/v1/me/follows/${encodeURIComponent(artistId)}`, {
    method: "POST",
  });
  if (!res.ok && res.status !== 204) {
    const text = await res.text().catch(() => "");
    throw new Error(`follow ${res.status}: ${text || res.statusText}`);
  }
}

/** Idempotent — deleting a non-existent follow still 204. */
export async function unfollowArtist(artistId: string): Promise<void> {
  const res = await apiFetch(`/v1/me/follows/${encodeURIComponent(artistId)}`, {
    method: "DELETE",
  });
  if (!res.ok && res.status !== 204) {
    const text = await res.text().catch(() => "");
    throw new Error(`unfollow ${res.status}: ${text || res.statusText}`);
  }
}

export async function listMyFollows(
  init?: RequestInit
): Promise<Paginated<FollowedArtist>> {
  const res = await apiFetch("/v1/me/follows", init);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`follows ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as Paginated<FollowedArtist>;
}

/** T-053 — public read of a collection by its share token. Unauthenticated.
 *  Returns null for 404 (no row, private, or deleted) — the API does not
 *  distinguish these cases. */
export async function getPublicCollection(
  shareId: string,
  init?: RequestInit
): Promise<CollectionDetail | null> {
  const res = await apiFetch(
    `/v1/collections/share/${encodeURIComponent(shareId)}`,
    init
  );
  if (res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `public collection ${res.status}: ${text || res.statusText}`
    );
  }
  return (await res.json()) as CollectionDetail;
}

export async function createCollection(input: {
  name: string;
  description?: string;
  is_public?: boolean;
}): Promise<CollectionSummary> {
  const res = await apiFetch("/v1/me/collections", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(input),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`create collection ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as CollectionSummary;
}

export async function patchCollection(
  id: string,
  input: { name?: string; description?: string | null; is_public?: boolean }
): Promise<CollectionSummary> {
  const res = await apiFetch(`/v1/me/collections/${encodeURIComponent(id)}`, {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(input),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`patch collection ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as CollectionSummary;
}

export async function deleteCollection(id: string): Promise<void> {
  const res = await apiFetch(`/v1/me/collections/${encodeURIComponent(id)}`, {
    method: "DELETE",
  });
  if (!res.ok && res.status !== 404) {
    const text = await res.text().catch(() => "");
    throw new Error(`delete collection ${res.status}: ${text || res.statusText}`);
  }
}

export async function addArtworkToCollection(
  collectionId: string,
  artworkId: string
): Promise<void> {
  const res = await apiFetch(
    `/v1/me/collections/${encodeURIComponent(collectionId)}/artworks`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ artwork_id: artworkId }),
    }
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`add artwork ${res.status}: ${text || res.statusText}`);
  }
}

export async function removeArtworkFromCollection(
  collectionId: string,
  artworkId: string
): Promise<void> {
  const res = await apiFetch(
    `/v1/me/collections/${encodeURIComponent(collectionId)}/artworks/${encodeURIComponent(artworkId)}`,
    { method: "DELETE" }
  );
  if (!res.ok && res.status !== 404) {
    const text = await res.text().catch(() => "");
    throw new Error(`remove artwork ${res.status}: ${text || res.statusText}`);
  }
}

// Formatters moved to `@/lib/format` so client components can call
// them without dragging `apiFetch`'s server-only Clerk import into
// the client bundle. Re-exported here for backward compatibility
// with existing callers (artworks/[id]/page.tsx, format.test.ts).
export {
  formatDimensions,
  formatPrice,
  formatMoney,
  formatBuyer,
  formatEdition,
} from "@/lib/format";

// ─────────────────────────────────────────────────────────────────────────────
// Studio (authed; artist-only)
// ─────────────────────────────────────────────────────────────────────────────

/** Fetch the artist record for the current Clerk user. Returns `null` if
 * the user isn't signed in (401) or has no artist row (404 from
 * `current_artist_id`) — both cases collapse to "not an artist (yet)"
 * from the UI's perspective. */
// ─────────────────────────────────────────────────────────────────────────────
// Onboarding (T-012 Phase 1) — mints an artist row + flips it to active.
// ─────────────────────────────────────────────────────────────────────────────

/** Body for `POST /v1/onboarding/start`. */
export interface StartOnboardingBody {
  display_name: string;
  location?: string;
  /** T-085 — "individual" (default) or "gallery". Omit to keep the
   * DB default of 'individual'. */
  entity_type?: "individual" | "gallery";
}

/** `POST /v1/onboarding/start` — creates the caller's `artists` row with
 * `status='pending'` and links `user_id`. Returns the new `StudioArtist`.
 * Throws if the API errors (already-onboarded, validation, 401). */
export async function startOnboarding(
  body: StartOnboardingBody
): Promise<StudioArtist> {
  const res = await apiFetch("/v1/onboarding/start", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`onboarding/start ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as StudioArtist;
}

/** `POST /v1/onboarding/complete` — flips `status: pending → active`.
 * Idempotent on already-active artists. */
export async function completeOnboarding(
  acceptTermsVersion?: string,
): Promise<StudioArtist> {
  // T-093 — publishing a page requires the current terms on file.
  const res = await apiFetch("/v1/onboarding/complete", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ accept_terms_version: acceptTermsVersion }),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `onboarding/complete ${res.status}: ${text || res.statusText}`
    );
  }
  return (await res.json()) as StudioArtist;
}

/** T-033 — copy behavioral signal keyed on the caller's anon_id over
 * to their now-known user_id. Idempotent: a second call is a no-op
 * because the WHERE clause server-side filters on `user_id IS NULL`.
 * Returns the counts so callers can log "merged N uploads". */
export interface MergeAnonymousResponse {
  uploads_merged: number;
  events_merged: number;
}

export async function mergeAnonymous(
  init?: RequestInit
): Promise<MergeAnonymousResponse> {
  const res = await apiFetch("/v1/me/merge-anonymous", {
    ...init,
    method: "POST",
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `me/merge-anonymous ${res.status}: ${text || res.statusText}`
    );
  }
  return (await res.json()) as MergeAnonymousResponse;
}

export async function getStudioMe(
  init?: RequestInit
): Promise<StudioArtist | null> {
  const res = await apiFetch("/v1/studio/me", init);
  // T-093 — 403 = suspended account; treat it like signed out.
  if (res.status === 401 || res.status === 403 || res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/me ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as StudioArtist;
}

/** T-083 — `GET /v1/me`. The current authenticated user, with the
 * `is_admin` flag used by `/admin/*` route gating. Returns null for
 * unauthenticated callers (401) so server components can treat that
 * the same as "not an admin." */
export interface Me {
  id: string;
  clerk_user_id: string;
  email: string;
  is_admin: boolean;
}
export async function getMe(init?: RequestInit): Promise<Me | null> {
  const res = await apiFetch("/v1/me", init);
  // T-093 — 403 = suspended account; treat it like signed out.
  if (res.status === 401 || res.status === 403 || res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`me ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as Me;
}

/** T-083 — admin queue row for `/admin/artists`. Joined with the
 * owning user's email + artwork count for sortable context. */
export interface AdminArtistItem {
  id: string;
  slug: string;
  display_name: string;
  email: string | null;
  status: "pending" | "active" | "paused" | "rejected";
  city: string | null;
  country: string | null;
  created_at: string;
  updated_at: string;
  artwork_count: number;
}

export async function listAdminArtists(
  opts: { status?: string; cursor?: string },
  init?: RequestInit,
): Promise<Paginated<AdminArtistItem>> {
  const usp = new URLSearchParams();
  if (opts.status) usp.set("status", opts.status);
  if (opts.cursor) usp.set("cursor", opts.cursor);
  const qs = usp.toString();
  const res = await apiFetch(`/v1/admin/artists${qs ? `?${qs}` : ""}`, init);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`admin/artists ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as Paginated<AdminArtistItem>;
}

export type AdminArtistTransition =
  | "approve"
  | "decline"
  | "pause"
  | "unpause";

/** Apply an admin transition to an artist. Returns the new (id, status)
 * tuple on success; throws for 403/404/409 with the API's message body
 * so the caller can surface it via `toUserMessage`. */
export async function adminArtistTransition(
  id: string,
  action: AdminArtistTransition,
  init?: RequestInit,
): Promise<{ id: string; status: string }> {
  const res = await apiFetch(
    `/v1/admin/artists/${encodeURIComponent(id)}/${action}`,
    { ...init, method: "POST" },
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `admin/artists/${action} ${res.status}: ${text || res.statusText}`,
    );
  }
  return (await res.json()) as { id: string; status: string };
}

/** T-083.3 — admin image-moderation queue row. `url` is the
 * CDN-served path built by the Rust handler so the web side doesn't
 * need to know the bucket layout. */
export interface AdminImageItem {
  id: string;
  artwork_id: string;
  artwork_title: string | null;
  artist_id: string;
  artist_slug: string;
  artist_display_name: string;
  s3_key: string;
  url: string;
  moderation_status: string;
  moderation_reason: string | null;
  is_primary: boolean;
  created_at: string;
}

export async function listAdminImages(
  opts: { status?: string; cursor?: string },
  init?: RequestInit,
): Promise<Paginated<AdminImageItem>> {
  const usp = new URLSearchParams();
  if (opts.status) usp.set("status", opts.status);
  if (opts.cursor) usp.set("cursor", opts.cursor);
  const qs = usp.toString();
  const res = await apiFetch(`/v1/admin/images${qs ? `?${qs}` : ""}`, init);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`admin/images ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as Paginated<AdminImageItem>;
}

export async function adminImageOverride(
  id: string,
  init?: RequestInit,
): Promise<{ id: string; moderation_status: string }> {
  const res = await apiFetch(
    `/v1/admin/images/${encodeURIComponent(id)}/override`,
    { ...init, method: "POST" },
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `admin/images/override ${res.status}: ${text || res.statusText}`,
    );
  }
  return (await res.json()) as { id: string; moderation_status: string };
}

/** T-083.5 — audit log row. `admin_email` is joined from the users
 * table; `null` means a system action (auto-promotion, scheduled job). */
export interface AuditLogEntry {
  id: string;
  admin_user_id: string | null;
  admin_email: string | null;
  action: string;
  target_kind: string;
  target_id: string | null;
  before_jsonb: unknown;
  after_jsonb: unknown;
  created_at: string;
}

export async function listAdminAuditLog(
  opts: { cursor?: string },
  init?: RequestInit,
): Promise<Paginated<AuditLogEntry>> {
  const usp = new URLSearchParams();
  if (opts.cursor) usp.set("cursor", opts.cursor);
  const qs = usp.toString();
  const res = await apiFetch(`/v1/admin/audit-log${qs ? `?${qs}` : ""}`, init);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`admin/audit-log ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as Paginated<AuditLogEntry>;
}

// ─────────────────────────────────────────────────────────────────────────────
// T-084.1 — operator stats
// ─────────────────────────────────────────────────────────────────────────────

export interface StatsResponse {
  counts: {
    users: TimeWindow;
    artists_active: TimeWindow;
    artworks_published: TimeWindow;
    inquiries_delivered: TimeWindow;
  };
  weekly_funnel: WeeklyFunnel[];
  admin_activity: {
    mutations_last_7d: number;
    last_mutation_at: string | null;
  };
}

export interface TimeWindow {
  total: number;
  last_7d: number;
  last_30d: number;
}

export interface WeeklyFunnel {
  week: string; // ISO date
  searches: number;
  views: number;
  inquiries_started: number;
  inquiries_submitted: number;
}

export async function getAdminStats(
  init?: RequestInit,
): Promise<StatsResponse> {
  const res = await apiFetch("/v1/admin/stats", init);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`admin/stats ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as StatsResponse;
}

/** Patch the current artist's settings. Body keys are optional; only
 * include the fields you intend to change. Returns the updated artist. */
export async function updateStudioSettings(
  body: StudioSettingsPatch,
  init?: RequestInit
): Promise<StudioArtist> {
  const res = await apiFetch("/v1/studio/settings", {
    ...init,
    method: "PATCH",
    headers: { "Content-Type": "application/json", ...(init?.headers ?? {}) },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/settings ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as StudioArtist;
}

/** List the current artist's artworks. `null` means "not an artist" — same
 * collapsed-failure pattern as `getStudioMe()`. */
export async function listMyArtworks(
  opts?: { status?: "draft" | "published" | "archived" | "all"; init?: RequestInit }
): Promise<Paginated<StudioArtworkSummary> | null> {
  const usp = new URLSearchParams();
  if (opts?.status) usp.set("status", opts.status);
  const qs = usp.toString();
  const res = await apiFetch(
    `/v1/studio/artworks${qs ? `?${qs}` : ""}`,
    opts?.init
  );
  if (res.status === 401 || res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/artworks ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as Paginated<StudioArtworkSummary>;
}

/** Studio detail view of a single artwork (includes drafts + images). */
export async function getStudioArtwork(
  id: string,
  init?: RequestInit
): Promise<StudioArtworkDetail | null> {
  const res = await apiFetch(
    `/v1/studio/artworks/${encodeURIComponent(id)}`,
    init
  );
  if (res.status === 401 || res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/artworks/:id ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as StudioArtworkDetail;
}

export async function createStudioArtwork(
  body: CreateArtworkBody
): Promise<StudioArtworkSummary> {
  const res = await apiFetch("/v1/studio/artworks", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/artworks ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as StudioArtworkSummary;
}

export async function patchStudioArtwork(
  id: string,
  body: PatchArtworkBody
): Promise<StudioArtworkSummary> {
  const res = await apiFetch(`/v1/studio/artworks/${encodeURIComponent(id)}`, {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/artworks/:id ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as StudioArtworkSummary;
}

/** List the calling artist's inquiry inbox (T-011 Phase 4). `null`
 * means "not an artist" — same collapsed-failure pattern as
 * `getStudioMe()`. */
export async function listStudioInquiries(opts?: {
  status?: "pending" | "delivered" | "all";
  init?: RequestInit;
}): Promise<Paginated<StudioInquiry> | null> {
  const usp = new URLSearchParams();
  if (opts?.status && opts.status !== "all") usp.set("status", opts.status);
  const qs = usp.toString();
  const res = await apiFetch(
    `/v1/studio/inquiries${qs ? `?${qs}` : ""}`,
    opts?.init
  );
  if (res.status === 401 || res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `studio/inquiries ${res.status}: ${text || res.statusText}`
    );
  }
  return (await res.json()) as Paginated<StudioInquiry>;
}

/** Send an artist reply on one inquiry (T-011 Phase 4b). Server
 * persists the row + enqueues a Resend send job. Returns the
 * newly-created reply (with `sent_at: null` until the worker runs). */
export async function postStudioInquiryReply(
  inquiryId: string,
  message: string,
): Promise<StudioInquiryReply> {
  const res = await apiFetch(
    `/v1/studio/inquiries/${encodeURIComponent(inquiryId)}/reply`,
    {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ message }),
    },
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `studio/inquiries/reply ${res.status}: ${text || res.statusText}`,
    );
  }
  return (await res.json()) as StudioInquiryReply;
}

/** Bulk mark-as-read on inbox view (T-011 Phase 4b). Returns the
 * count actually flipped — ignored ids (other artists', already
 * read) silently drop out of the count without erroring. */
export async function markStudioInquiriesRead(
  ids: string[],
): Promise<{ updated: number }> {
  const res = await apiFetch(`/v1/studio/inquiries/read`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ ids }),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `studio/inquiries/read ${res.status}: ${text || res.statusText}`,
    );
  }
  return (await res.json()) as { updated: number };
}

export async function deleteStudioArtwork(id: string): Promise<void> {
  const res = await apiFetch(`/v1/studio/artworks/${encodeURIComponent(id)}`, {
    method: "DELETE",
  });
  if (res.status === 204) return;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/artworks/:id ${res.status}: ${text || res.statusText}`);
  }
}

export async function addStudioArtworkImage(
  id: string,
  body: { s3_key: string; is_primary?: boolean; width?: number; height?: number }
): Promise<StudioImage> {
  const res = await apiFetch(
    `/v1/studio/artworks/${encodeURIComponent(id)}/images`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    }
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `studio/artworks/:id/images ${res.status}: ${text || res.statusText}`
    );
  }
  return (await res.json()) as StudioImage;
}

// Studio locations (T-038 G3) — CRUD for "Where to see my work."

export async function listStudioLocations(
  init?: RequestInit
): Promise<StudioLocation[] | null> {
  const res = await apiFetch("/v1/studio/locations", init);
  if (res.status === 401 || res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `studio/locations ${res.status}: ${text || res.statusText}`
    );
  }
  return (await res.json()) as StudioLocation[];
}

export async function createStudioLocation(
  body: CreateLocationBody
): Promise<StudioLocation> {
  const res = await apiFetch("/v1/studio/locations", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `studio/locations POST ${res.status}: ${text || res.statusText}`
    );
  }
  return (await res.json()) as StudioLocation;
}

export async function patchStudioLocation(
  id: string,
  body: PatchLocationBody
): Promise<StudioLocation> {
  const res = await apiFetch(`/v1/studio/locations/${encodeURIComponent(id)}`, {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `studio/locations PATCH ${res.status}: ${text || res.statusText}`
    );
  }
  return (await res.json()) as StudioLocation;
}

export async function deleteStudioLocation(id: string): Promise<void> {
  const res = await apiFetch(
    `/v1/studio/locations/${encodeURIComponent(id)}`,
    { method: "DELETE" }
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `studio/locations DELETE ${res.status}: ${text || res.statusText}`
    );
  }
}

// ─────────────────────────────────────────────────────────────────────────────
// Visual search — uploads + modifier list (T-010 Phase D)
// ─────────────────────────────────────────────────────────────────────────────

/** `GET /v1/modifiers` — static registry the search-page button row
 * iterates over. Returns `[]` if the call fails (page still renders
 * with no modifier row). */
export async function listSearchModifiers(
  init?: RequestInit
): Promise<SearchModifier[]> {
  const res = await apiFetch("/v1/modifiers", init);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`modifiers ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as SearchModifier[];
}

/** `POST /v1/uploads/image` — multipart upload. Server-side only; the
 * Bearer / anon-id forwarding lives in `apiFetch`. */
export async function uploadImageForSearch(
  file: { name: string; type: string; bytes: Uint8Array }
): Promise<UploadAck> {
  // Build a multipart body by hand. The browser would normally do this
  // for us, but server actions hand us `File` -> we re-serialize before
  // forwarding to the Rust API.
  const boundary = `----wander-${crypto.randomUUID()}`;
  const enc = new TextEncoder();
  const head = enc.encode(
    `--${boundary}\r\n` +
      `Content-Disposition: form-data; name="image"; filename="${file.name}"\r\n` +
      `Content-Type: ${file.type}\r\n\r\n`
  );
  const tail = enc.encode(`\r\n--${boundary}--\r\n`);
  const body = new Uint8Array(head.length + file.bytes.length + tail.length);
  body.set(head, 0);
  body.set(file.bytes, head.length);
  body.set(tail, head.length + file.bytes.length);

  const res = await apiFetch("/v1/uploads/image", {
    method: "POST",
    headers: { "Content-Type": `multipart/form-data; boundary=${boundary}` },
    body,
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`uploads/image ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as UploadAck;
}

export async function removeStudioArtworkImage(
  artworkId: string,
  imageId: string
): Promise<void> {
  const res = await apiFetch(
    `/v1/studio/artworks/${encodeURIComponent(artworkId)}/images/${encodeURIComponent(imageId)}`,
    { method: "DELETE" }
  );
  if (res.status === 204) return;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `studio/artworks/:id/images ${res.status}: ${text || res.statusText}`
    );
  }
}

// ─────────────────────────────────────────────────────────────────────────────
// T-068 — Notification preferences
// ─────────────────────────────────────────────────────────────────────────────

export interface NotificationPreferences {
  /** Master kill switch. False = no notification emails of any kind
   *  (transactional emails still go through). */
  global_enabled: boolean;
  /** Per-kind state. Keys are snake_case kind names; values are
   *  whether that kind is currently enabled for this user.
   *  Always includes every user-facing kind with defaults filled in. */
  kinds: Record<string, boolean>;
}

export async function getNotificationPreferences(
  init?: RequestInit
): Promise<NotificationPreferences> {
  const res = await apiFetch("/v1/me/notification-preferences", init);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `notification-preferences ${res.status}: ${text || res.statusText}`
    );
  }
  return (await res.json()) as NotificationPreferences;
}

export async function patchNotificationPreferences(input: {
  global_enabled?: boolean;
  kinds?: Record<string, boolean>;
}): Promise<NotificationPreferences> {
  const res = await apiFetch("/v1/me/notification-preferences", {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(input),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `notification-preferences PATCH ${res.status}: ${text || res.statusText}`
    );
  }
  return (await res.json()) as NotificationPreferences;
}

export interface UnsubscribeAck {
  kind: string;
  friendly_label: string;
}

/** Public — no auth. The signed token in the body IS the credential. */
export async function unsubscribeWithToken(
  token: string,
  init?: RequestInit
): Promise<UnsubscribeAck> {
  const res = await apiFetch("/v1/notifications/unsubscribe", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ token }),
    ...init,
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`unsubscribe ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as UnsubscribeAck;
}

// ─────────────────────────────────────────────────────────────────────────────
// T-052c — anonymous pending intents
// ─────────────────────────────────────────────────────────────────────────────

/** T-050.3 — forward a batched events payload to the api. Used by the
 *  `/api/events` route as a thin bridge so the browser can post
 *  same-origin (cookie scoped to wander.gallery, not api.wander.gallery).
 *  Returns the raw Response so the bridge can mirror status codes. */
export async function postEvents(body: unknown): Promise<Response> {
  return apiFetch("/v1/events", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

// ─────────────────────────────────────────────────────────────────────────────
// T-061 — first-session taste calibrator
// ─────────────────────────────────────────────────────────────────────────────

export type CalibrateArtwork = {
  artwork_id: string;
  title: string | null;
  artist_name: string;
  artist_slug: string;
  image_url: string;
  neighborhood_slug: string;
};

export type CalibratePair = {
  id: string;
  left: CalibrateArtwork;
  right: CalibrateArtwork;
};

export type CalibratePairsResponse = { pairs: CalibratePair[] };

/** SSR-friendly fetch for the homepage panel. Returns an empty array
 *  on failure rather than throwing — calibrator is an optional flourish,
 *  not a critical surface. */
export async function getCalibratePairs(
  init?: RequestInit,
): Promise<CalibratePairsResponse> {
  const res = await apiFetch("/v1/calibrate/pairs", init);
  if (!res.ok) {
    return { pairs: [] };
  }
  return (await res.json()) as CalibratePairsResponse;
}

/** Forward a single pick from the `/api/calibrate/pick` bridge route. */
export async function postCalibratePick(body: unknown): Promise<Response> {
  return apiFetch("/v1/calibrate/pick", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

// ─────────────────────────────────────────────────────────────────────────────
// T-056 — personalised recommendations
// ─────────────────────────────────────────────────────────────────────────────

export type ForYouResponse = {
  items: ArtworkSummary[];
  /** True when the user clears `interaction_count >= 5` and has a taste
   *  vector. False is the cold-start case; the homepage falls back to
   *  the default surface in that case. */
  eligible: boolean;
};

/** SSR-friendly fetch for the homepage "For you" row. Falls back to
 *  `{eligible: false, items: []}` on any failure so a transient blip
 *  doesn't break the page — the fallback row still renders. */
export async function getForYou(init?: RequestInit): Promise<ForYouResponse> {
  try {
    const res = await apiFetch("/v1/me/recommendations/for-you", init);
    if (!res.ok) return { items: [], eligible: false };
    return (await res.json()) as ForYouResponse;
  } catch {
    return { items: [], eligible: false };
  }
}

// ─────────────────────────────────────────────────────────────────────────────
// T-058 — series (studio CRUD + public reads)
// ─────────────────────────────────────────────────────────────────────────────

/** Studio-side view of a series. Includes the editable fields the
 *  public shape hides (`cover_artwork_id` + timestamps). */
export interface StudioSeries {
  id: string;
  slug: string;
  title: string;
  statement: string | null;
  cover_artwork_id: string | null;
  cover_image_url: string | null;
  artwork_count: number;
  created_at: string;
  updated_at: string;
}

export interface CreateSeriesBody {
  title: string;
  statement?: string | null;
  cover_artwork_id?: string | null;
}

export interface PatchSeriesBody {
  /** Setting title also re-derives the slug — a collision returns 409. */
  title?: string;
  statement?: string | null;
  cover_artwork_id?: string | null;
}

export interface SeriesMembershipAck {
  added: number;
  removed: number;
  artwork_count: number;
}

/** Public-side summary; same shape as `core::models::SeriesSummary`. */
export interface PublicSeries {
  id: string;
  slug: string;
  title: string;
  statement: string | null;
  cover_image_url: string | null;
  artwork_count: number;
}

export interface PublicSeriesDetail {
  series: PublicSeries;
  artist: ArtistSummaryLite;
  artworks: Paginated<ArtworkSummary>;
}

/** Subset of the public ArtistSummary we render on the series detail
 *  page — the heavy `representative_image_urls` field is empty in this
 *  context (the series's own artworks fill the grid). */
export interface ArtistSummaryLite {
  id: string;
  slug: string;
  display_name: string;
  location: string | null;
  city: string | null;
  country: string | null;
  representative_image_urls: string[];
}

export async function listStudioSeries(
  init?: RequestInit,
): Promise<{ items: StudioSeries[] } | null> {
  const res = await apiFetch("/v1/studio/series", init);
  if (res.status === 401 || res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/series ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as { items: StudioSeries[] };
}

export async function getStudioSeries(
  id: string,
  init?: RequestInit,
): Promise<StudioSeries | null> {
  const res = await apiFetch(
    `/v1/studio/series/${encodeURIComponent(id)}`,
    init,
  );
  if (res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/series/:id ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as StudioSeries;
}

export async function createStudioSeries(
  body: CreateSeriesBody,
): Promise<StudioSeries> {
  const res = await apiFetch("/v1/studio/series", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (res.status === 409) {
    throw new Error("conflict");
  }
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/series ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as StudioSeries;
}

export async function patchStudioSeries(
  id: string,
  body: PatchSeriesBody,
): Promise<StudioSeries> {
  const res = await apiFetch(`/v1/studio/series/${encodeURIComponent(id)}`, {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (res.status === 409) {
    throw new Error("conflict");
  }
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/series/:id ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as StudioSeries;
}

export async function deleteStudioSeries(id: string): Promise<void> {
  const res = await apiFetch(`/v1/studio/series/${encodeURIComponent(id)}`, {
    method: "DELETE",
  });
  if (!res.ok && res.status !== 204) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `studio/series/:id DELETE ${res.status}: ${text || res.statusText}`,
    );
  }
}

/** Bulk-set series membership. Replaces in one transaction: artworks
 *  in `artwork_ids` get assigned; artworks currently in this series but
 *  NOT in the list get cleared. */
export async function setSeriesArtworks(
  id: string,
  artwork_ids: string[],
): Promise<SeriesMembershipAck> {
  const res = await apiFetch(
    `/v1/studio/series/${encodeURIComponent(id)}/artworks`,
    {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ artwork_ids }),
    },
  );
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `studio/series/:id/artworks ${res.status}: ${text || res.statusText}`,
    );
  }
  return (await res.json()) as SeriesMembershipAck;
}

export async function listArtistSeries(
  artistSlug: string,
  init?: RequestInit,
): Promise<{ items: PublicSeries[] }> {
  const res = await apiFetch(
    `/v1/artists/${encodeURIComponent(artistSlug)}/series`,
    init,
  );
  if (!res.ok) {
    return { items: [] };
  }
  return (await res.json()) as { items: PublicSeries[] };
}

export async function getArtistSeriesDetail(
  artistSlug: string,
  seriesSlug: string,
  init?: RequestInit,
): Promise<PublicSeriesDetail | null> {
  const res = await apiFetch(
    `/v1/artists/${encodeURIComponent(artistSlug)}/series/${encodeURIComponent(seriesSlug)}`,
    init,
  );
  if (res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(
      `artist series detail ${res.status}: ${text || res.statusText}`,
    );
  }
  return (await res.json()) as PublicSeriesDetail;
}

/** Queue a "follow this artist when I sign up" intent against the
 *  anon-id cookie. The merge-anonymous handler drains + replays after
 *  sign-in. Idempotent. Best-effort — failures are non-fatal (the user
 *  can re-click after sign-in). */
export async function queueAnonFollow(
  artistId: string,
  init?: RequestInit
): Promise<void> {
  const res = await apiFetch(
    `/v1/anon/pending/follows/${encodeURIComponent(artistId)}`,
    { method: "POST", ...init }
  );
  if (!res.ok && res.status !== 204) {
    const text = await res.text().catch(() => "");
    throw new Error(`queue-anon-follow ${res.status}: ${text || res.statusText}`);
  }
}

// ─────────────────────────────────────────────────────────────────────────────
// T-086 — consent-first draft profiles + private preview links
// ─────────────────────────────────────────────────────────────────────────────

/** Row on `/admin/drafts`. */
export interface AdminDraftItem {
  id: string;
  slug: string;
  display_name: string;
  entity_type: "individual" | "gallery";
  location: string | null;
  website_url: string | null;
  consent_note: string;
  claimed: boolean;
  /** Email of the owning account once claimed or assigned. */
  owner_email: string | null;
  status: "pending" | "active" | "paused" | "rejected";
  artwork_count: number;
  live_link_expires_at: string | null;
  editing: boolean;
  created_at: string;
}

export interface CreateDraftBody {
  display_name: string;
  entity_type?: "individual" | "gallery";
  location?: string;
  website_url?: string;
  /** T-095 — street address; becomes the page's map pin. */
  address?: string;
  consent_note: string;
}

export interface DraftPreviewLink {
  token: string;
  path: string;
  expires_at: string;
}

async function adminDraftFetch(
  path: string,
  init: RequestInit,
  label: string,
): Promise<Response> {
  const res = await apiFetch(path, init);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`${label} ${res.status}: ${text || res.statusText}`);
  }
  return res;
}

export async function listAdminDrafts(
  init?: RequestInit,
): Promise<{ items: AdminDraftItem[] }> {
  const res = await adminDraftFetch("/v1/admin/drafts", init ?? {}, "admin/drafts");
  return (await res.json()) as { items: AdminDraftItem[] };
}

export async function createAdminDraft(
  body: CreateDraftBody,
): Promise<AdminDraftItem> {
  const res = await adminDraftFetch(
    "/v1/admin/drafts",
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    },
    "admin/drafts create",
  );
  return (await res.json()) as AdminDraftItem;
}

export async function startEditingDraft(id: string): Promise<void> {
  await adminDraftFetch(
    `/v1/admin/drafts/${encodeURIComponent(id)}/edit`,
    { method: "POST" },
    "admin/drafts edit",
  );
}

export async function stopEditingDraft(): Promise<void> {
  await adminDraftFetch(
    "/v1/admin/drafts/editing",
    { method: "DELETE" },
    "admin/drafts stop-editing",
  );
}

export async function createDraftPreviewLink(
  id: string,
): Promise<DraftPreviewLink> {
  const res = await adminDraftFetch(
    `/v1/admin/drafts/${encodeURIComponent(id)}/preview-link`,
    { method: "POST" },
    "admin/drafts preview-link",
  );
  return (await res.json()) as DraftPreviewLink;
}

export type AssignDraftResult =
  | { ok: true; item: AdminDraftItem }
  | { ok: false; message: string };

/** Give a draft page to an existing account by email. Expected refusals
 * (no such account, account already has a page, page already published)
 * come back with the API's human-readable reason. */
export async function assignDraft(
  id: string,
  email: string,
): Promise<AssignDraftResult> {
  const res = await apiFetch(
    `/v1/admin/drafts/${encodeURIComponent(id)}/assign`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ email }),
    },
  );
  if (res.status === 400 || res.status === 409) {
    const body = (await res.json().catch(() => null)) as { detail?: string } | null;
    const detail = (body?.detail ?? "").replace(/^(bad request|conflict): /, "");
    const message = detail ? detail.charAt(0).toUpperCase() + detail.slice(1) : "";
    return { ok: false, message: message || "Couldn't assign the page." };
  }
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`admin/drafts assign ${res.status}: ${text || res.statusText}`);
  }
  return { ok: true, item: (await res.json()) as AdminDraftItem };
}

export async function takedownDraft(id: string): Promise<void> {
  await adminDraftFetch(
    `/v1/admin/drafts/${encodeURIComponent(id)}/takedown`,
    { method: "POST" },
    "admin/drafts takedown",
  );
}

/** Public preview payload. `null` for any dead link (unknown, expired,
 * revoked, claimed or removed — the API doesn't distinguish). */
export interface DraftPreview {
  artist: ArtistFull;
  /** First page; `next_cursor` continues it (T-095). */
  artworks: ArtworkSummary[];
  next_cursor?: string | null;
  artwork_count?: number;
  creators?: CreatorCount[];
  locations: PublicArtistLocation[];
  expires_at: string;
}

export async function getDraftPreview(
  token: string,
  init?: RequestInit,
): Promise<DraftPreview | null> {
  const res = await apiFetch(`/v1/preview/${encodeURIComponent(token)}`, init);
  if (res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`preview ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as DraftPreview;
}

/** One artwork on a draft, in full, through its private link. `null`
 * for a dead link or an artwork that isn't on that draft. */
export async function getDraftPreviewArtwork(
  token: string,
  id: string,
  init?: RequestInit,
): Promise<ArtworkFull | null> {
  const res = await apiFetch(
    `/v1/preview/${encodeURIComponent(token)}/artworks/${encodeURIComponent(id)}`,
    init,
  );
  if (res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`preview artwork ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as ArtworkFull;
}

export type ClaimPreviewResult =
  | { ok: true; slug: string }
  | {
      ok: false;
      reason:
        | "signed_out"
        | "admin"
        | "has_profile"
        | "gone"
        // T-093 — terms not accepted / changed since the page loaded.
        | "terms_required"
        | "terms_changed";
    };

/** Claim a draft for the signed-in user. Expected refusals come back
 * as a result rather than a throw so the page can explain them. */
export async function claimDraftPreview(
  token: string,
  acceptTermsVersion: string,
): Promise<ClaimPreviewResult> {
  const res = await apiFetch(
    `/v1/preview/${encodeURIComponent(token)}/claim`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ accept_terms_version: acceptTermsVersion }),
    },
  );
  if (res.status === 401) return { ok: false, reason: "signed_out" };
  if (res.status === 403) return { ok: false, reason: "admin" };
  if (res.status === 400) return { ok: false, reason: "terms_required" };
  if (res.status === 409) {
    const text = await res.text().catch(() => "");
    return {
      ok: false,
      reason: /terms of use have been updated/i.test(text) ? "terms_changed" : "has_profile",
    };
  }
  if (res.status === 404) return { ok: false, reason: "gone" };
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`preview claim ${res.status}: ${text || res.statusText}`);
  }
  const artist = (await res.json()) as StudioArtist;
  return { ok: true, slug: artist.slug };
}

/** Remove a draft via its link. Resolves for 204 and for an
 * already-dead link (nothing left to remove either way). */
export async function removeDraftPreview(token: string): Promise<void> {
  const res = await apiFetch(
    `/v1/preview/${encodeURIComponent(token)}/remove`,
    { method: "POST" },
  );
  if (res.status === 404 || res.ok) return;
  const text = await res.text().catch(() => "");
  throw new Error(`preview remove ${res.status}: ${text || res.statusText}`);
}

// ── T-093 — trust & safety ──────────────────────────────────────────────

export interface CreateReportBody {
  target_kind: "artist" | "artwork";
  target_id: string;
  reason: string;
  details: string;
  reporter_name?: string;
  reporter_email?: string;
  good_faith_confirmed?: boolean;
}

/** `POST /v1/reports` — anyone may report. Validation problems come back
 * as `{ ok: false, message }` so the dialog can show them inline. */
export async function createReport(
  body: CreateReportBody,
): Promise<{ ok: true } | { ok: false; message: string }> {
  const res = await apiFetch("/v1/reports", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (res.ok) return { ok: true };
  const text = await res.text().catch(() => "");
  if (res.status === 400) {
    return { ok: false, message: problemDetail(text) ?? "Please check the form." };
  }
  if (res.status === 404) {
    return { ok: false, message: "That page no longer exists." };
  }
  if (res.status === 429) {
    return {
      ok: false,
      message: "You've sent several reports recently. Try again later, or email info@wander.gallery.",
    };
  }
  throw new Error(`report ${res.status}: ${text || res.statusText}`);
}

export type ReportStatus = "open" | "actioned" | "dismissed";

export interface AdminReportItem {
  id: string;
  target_kind: "artist" | "artwork";
  target_id: string;
  reason: string;
  details: string;
  reporter_name: string | null;
  reporter_email: string | null;
  good_faith_confirmed: boolean;
  status: ReportStatus;
  resolution_note: string | null;
  resolved_at: string | null;
  created_at: string;
  target_label: string | null;
  target_path: string | null;
  artist_id: string | null;
  artist_status: string | null;
  artwork_status: string | null;
  artwork_removed: boolean | null;
  owner_user_id: string | null;
  owner_email: string | null;
  owner_suspended: boolean | null;
}

export async function listAdminReports(opts: {
  status?: ReportStatus;
  cursor?: string;
}): Promise<{ items: AdminReportItem[]; next_cursor: string | null }> {
  const qs = new URLSearchParams();
  if (opts.status) qs.set("status", opts.status);
  if (opts.cursor) qs.set("cursor", opts.cursor);
  const q = qs.toString();
  const res = await apiFetch(`/v1/admin/reports${q ? `?${q}` : ""}`);
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`admin/reports ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as { items: AdminReportItem[]; next_cursor: string | null };
}

async function adminPost(path: string, body?: unknown): Promise<unknown> {
  const res = await apiFetch(path, {
    method: "POST",
    ...(body === undefined
      ? {}
      : { headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) }),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(problemDetail(text) ?? `${path} ${res.status}: ${text || res.statusText}`);
  }
  return res.json();
}

export async function resolveAdminReport(
  id: string,
  status: "actioned" | "dismissed",
  note: string,
): Promise<void> {
  await adminPost(`/v1/admin/reports/${encodeURIComponent(id)}/resolve`, { status, note });
}

export async function adminRemoveArtwork(id: string, reason: string): Promise<void> {
  await adminPost(`/v1/admin/artworks/${encodeURIComponent(id)}/remove`, { reason });
}

export async function adminRestoreArtwork(id: string): Promise<void> {
  await adminPost(`/v1/admin/artworks/${encodeURIComponent(id)}/restore`);
}

export async function adminSuspendUser(id: string, reason: string): Promise<void> {
  await adminPost(`/v1/admin/users/${encodeURIComponent(id)}/suspend`, { reason });
}

export async function adminUnsuspendUser(id: string): Promise<void> {
  await adminPost(`/v1/admin/users/${encodeURIComponent(id)}/unsuspend`);
}

// ── Shop import (T-095) ─────────────────────────────────────────────────

export type ShopPlatform = "bigcartel" | "shopify" | "woocommerce";

export interface ShopPreviewSample {
  title: string;
  creator_name: string | null;
  year_created: number | null;
  medium: string | null;
  price_cents: number | null;
  currency: string;
  sold_out: boolean;
  image_url: string | null;
}

export interface ShopPreview {
  platform: ShopPlatform;
  platform_label: string;
  shop_url: string;
  currency: string;
  product_count: number;
  sold_out_count: number;
  without_images: number;
  truncated: boolean;
  /** Gallery pages credit each work's artist. */
  credits_artists: boolean;
  samples: ShopPreviewSample[];
}

export interface ShopRun {
  id: string;
  trigger: "manual" | "sync";
  status: "queued" | "running" | "done" | "failed";
  total: number;
  created: number;
  updated: number;
  unchanged: number;
  skipped: number;
  failed: number;
  pending: number;
  error: string | null;
  started_at: string | null;
  finished_at: string | null;
}

export interface ShopStatus {
  source: {
    id: string;
    platform: ShopPlatform;
    shop_url: string;
    sync_enabled: boolean;
    publish_new: boolean;
    last_synced_at: string | null;
  } | null;
  latest_run: ShopRun | null;
  failures: { name: string | null; error: string | null }[];
  draft_count: number;
  imported_count: number;
}

export type ShopResult<T> = { ok: true; value: T } | { ok: false; message: string };

async function shopCall<T>(path: string, init: RequestInit): Promise<ShopResult<T>> {
  const res = await apiFetch(path, init);
  const text = await res.text().catch(() => "");
  if (res.ok) {
    return { ok: true, value: (text ? JSON.parse(text) : null) as T };
  }
  if (res.status === 400 || res.status === 409) {
    return { ok: false, message: problemDetail(text) ?? "Please check the address." };
  }
  throw new Error(`${path} ${res.status}: ${text || res.statusText}`);
}

/** `GET /v1/studio/shop` — null when the caller has no artist page. */
export async function getStudioShop(init?: RequestInit): Promise<ShopStatus | null> {
  const res = await apiFetch("/v1/studio/shop", init);
  if (res.status === 401 || res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/shop ${res.status}: ${text || res.statusText}`);
  }
  return (await res.json()) as ShopStatus;
}

export async function previewStudioShop(url: string): Promise<ShopResult<ShopPreview>> {
  return shopCall("/v1/studio/shop/preview", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ url }),
  });
}

export async function importStudioShop(body: {
  url: string;
  rights_confirmed: boolean;
  sync_enabled: boolean;
  publish: boolean;
}): Promise<ShopResult<{ run_id: string }>> {
  return shopCall("/v1/studio/shop/import", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}

export async function patchStudioShop(body: {
  sync_enabled?: boolean;
  publish_new?: boolean;
}): Promise<ShopResult<null>> {
  return shopCall("/v1/studio/shop", {
    method: "PATCH",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}

export async function disconnectStudioShop(): Promise<ShopResult<null>> {
  return shopCall("/v1/studio/shop", { method: "DELETE" });
}

export async function publishStudioShopDrafts(): Promise<ShopResult<{ published: number }>> {
  return shopCall("/v1/studio/shop/publish", { method: "POST" });
}

// ─────────────────────────────────────────────────────────────────────────────
// T-096 — the order a gallery's artists appear in on its page.
// ─────────────────────────────────────────────────────────────────────────────

/** `GET /v1/studio/creators` — every artist the page credits, in display
 * order. Null when the caller has no page. */
export async function listStudioCreators(init?: RequestInit): Promise<CreatorCount[] | null> {
  const res = await apiFetch("/v1/studio/creators", init);
  if (res.status === 401 || res.status === 404) return null;
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/creators ${res.status}: ${text || res.statusText}`);
  }
  return ((await res.json()) as { items: CreatorCount[] }).items;
}

/** `PUT /v1/studio/creators/order` — save the order; returns the list as
 * the page will now show it. */
export async function setStudioCreatorOrder(names: string[]): Promise<CreatorCount[]> {
  const res = await apiFetch("/v1/studio/creators/order", {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ names }),
  });
  if (!res.ok) {
    const text = await res.text().catch(() => "");
    throw new Error(`studio/creators/order ${res.status}: ${text || res.statusText}`);
  }
  return ((await res.json()) as { items: CreatorCount[] }).items;
}
