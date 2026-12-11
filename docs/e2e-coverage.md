# E2E coverage register

Authoritative map from **user-visible feature** → **Playwright spec** →
**status**. Read this before shipping a feature to figure out what
should be tested at Tier 2, and update it as part of the same commit
when you ship — see [`CLAUDE.md`](../CLAUDE.md) → "E2E coverage
discipline".

**Related:** [`TESTING.md`](../TESTING.md) covers the four-tier testing
posture (Rust integration / Vitest units / Playwright / CI); this file
is only the Tier-2 register.

---

## Legend

- ✅ **Covered** — a spec exercises the flow end-to-end
- 🟡 **Partial** — spec exists but doesn't cover the full flow
  (surface / assertion gap noted)
- ⏳ **Gap** — user-visible flow with no E2E coverage; **write one
  or explicitly defer here with a reason**
- 🚫 **Deliberately skipped** — infrastructure / cost / determinism
  reason means E2E isn't the right tier

Every ⏳ row is an implicit ticket. Move to ✅ when a spec lands, or
downgrade to 🚫 with the reason if you decide it's not worth it.

---

## Discovery + browse (anonymous)

| Feature | Spec | Status |
|---|---|---|
| Homepage renders hero + neighborhoods + recent grid | [`01-home`](../e2e/tests/01-home.spec.ts) | ✅ |
| Keyword search → results page | [`02-search-keyword`](../e2e/tests/02-search-keyword.spec.ts) | ✅ |
| Card → artwork detail + "More like this" | [`03-artwork-detail`](../e2e/tests/03-artwork-detail.spec.ts) | ✅ |
| Card → artist portfolio | [`04-artist-portfolio`](../e2e/tests/04-artist-portfolio.spec.ts) | ✅ |
| Neighborhood index → detail | [`05-neighborhoods`](../e2e/tests/05-neighborhoods.spec.ts) | ✅ |
| Unknown slugs → 404 | [`06-not-found`](../e2e/tests/06-not-found.spec.ts) | ✅ |
| Impossible filter → empty state | [`07-empty-state`](../e2e/tests/07-empty-state.spec.ts) | ✅ |
| Location filter narrows results | [`08-location-filter`](../e2e/tests/08-location-filter.spec.ts) | ✅ |
| FilterBar (medium / price / availability / location) | [`16-filter-bar`](../e2e/tests/16-filter-bar.spec.ts) | ✅ |
| Visual search modifiers (image_upload_id shell) | [`19-visual-search-modifiers`](../e2e/tests/19-visual-search-modifiers.spec.ts) | 🟡 no real upload — Jina stub gap |
| Geography map mode (`?map=1`) | [`20-geography-search-map`](../e2e/tests/20-geography-search-map.spec.ts) | 🟡 shell only — seed has no `artist_locations` rows |
| Artwork image viewer — click main opens lightbox, Escape closes | [`29-artwork-image-viewer`](../e2e/tests/29-artwork-image-viewer.spec.ts) | ✅ |
| Artwork image viewer — thumbnail-swap on multi-image work | [`43-artwork-image-viewer-thumbnails`](../e2e/tests/43-artwork-image-viewer-thumbnails.spec.ts) | ✅ uses seed's 2-image Crimson Field |
| Series detail on `/artists/[slug]/series/[seriesSlug]` (T-058.3) | [`42-series-detail`](../e2e/tests/42-series-detail.spec.ts) | ✅ smoke + unknown-slug 404, uses seed's `blue-period` |
| "For you" row on homepage (T-056.2) | — | 🚫 personalisation is behind `SEARCH_PERSONALIZE_ENABLED`, deterministic assertion hard; cover once flag is on |
| Refine-with-text on `/search` (T-082) | — | 🚫 feature-flagged off (`NEXT_PUBLIC_REFINE_ENABLED`) pre-launch; add when flipped on |
| Medium-taxonomy multi-value filter (T-073) | — | 🟡 covered generically by `16-filter-bar`; multi-value chip behavior not explicitly asserted |
| Size-band chips (T-070) | — | 🟡 same — chips exist under FilterBar tests but no explicit assertion |
| Currency-aware price filter — bucket click (T-080) | [`31-price-filter`](../e2e/tests/31-price-filter.spec.ts) | ✅ |

## Inquire

| Feature | Spec | Status |
|---|---|---|
| Anonymous inquire → dev verify link resolves | [`09-inquire-anonymous`](../e2e/tests/09-inquire-anonymous.spec.ts) | ✅ |
| Bogus verify token → not-found copy | [`11-inquiry-verify-bogus`](../e2e/tests/11-inquiry-verify-bogus.spec.ts) | ✅ |
| Signed-in inquire (no verify step) | [`13-inquire-signed-in`](../e2e/tests/13-inquire-signed-in.spec.ts) | ✅ |
| Studio inbox (two-pane, URL-driven `?id=`) | [`22-studio-inquiries-signed-in`](../e2e/tests/22-studio-inquiries-signed-in.spec.ts) | 🟡 predates 2026-07-01 UX rewrite — reload + selection persistence not asserted |
| Inbound email reply appears in thread (T-054) | — | 🚫 needs local SMTP + Worker; deferred to smoke tier |
| Unread inquiry badge on StudioSidebar (T-074) | [`49-unread-inquiry-badge-artist-signed-in`](../e2e/tests/49-unread-inquiry-badge-artist-signed-in.spec.ts) | ✅ uses the T-069 test-fixture seam (`POST /v1/testfixtures/inquiry`) |

## Trust & safety + policies (T-093)

| Feature | Spec | Status |
|---|---|---|
| Anonymous "Report" on an artwork: inline validation, copyright asks for name/email/good-faith, submit → toast | [`59-report-anonymous`](../e2e/tests/59-report-anonymous.spec.ts) | ✅ writes a `content_reports` row |
| "Report" on an artist page | — | 🟡 same `ReportButton` as artworks (covered above); add an artist-page variant if the placement changes |
| `/terms`, `/seller-terms`, `/content-policy` render with version dates; home footer links | [`60-policy-pages`](../e2e/tests/60-policy-pages.spec.ts) | ✅ |
| Onboarding publish refused until the terms box is ticked | [`21-onboarding-signed-in`](../e2e/tests/21-onboarding-signed-in.spec.ts) | ✅ API side `onboarding_test` (400 without, 409 stale version) |
| Preview claim needs the terms box (T-086 + T-093) | — | ⏳ fold into the T-086 claim spec below once it exists: claim without ticking → inline "accept the terms"; tick → lands in `/studio`. API side `drafts_test::claim_requires_terms_acceptance` |
| Payouts: seller-agreement box before "Set up payouts" | — | ⏳ `/studio/settings/payouts` as a fresh artist: click without ticking → FieldError; ticked → Stripe redirect (needs Stripe — pair with the M-06 row). `seller_terms_accepted` hides the box once on file |
| Studio "Made with AI" checkbox → artwork page "Made with: AI" row | — | ⏳ open `/studio?id=<seeded>`, tick, save → toast; artwork page shows the row. API side `trust_safety_test::made_with_ai_round_trips_to_public_detail` |
| Admin `/admin/reports`: list, remove artwork, suspend owner, close as actioned / dismiss | — | ⏳ admin storage state + a report created via the anon spec. Assert: remove needs a note (FieldError), confirm → toast, artwork 404s publicly; Dismiss moves the row to the Dismissed tab. API side `trust_safety_test` |
| Studio shows "Wander removed this artwork" notice; save refused | — | ⏳ needs an admin-removed fixture; API 409 covered in `trust_safety_test` |
| Suspended account: signed-in pages treat them as signed out | — | 🚫 needs a second Clerk identity suspended mid-run; API 403 covered in `trust_safety_test::suspended_account_is_locked_out_and_page_paused` |
| Unclaimed draft pages auto-deleted 60 days after their link is shared | — | 🚫 cron-driven (EventBridge `drafts-expire-kickoff`); covered by `trust_safety_test::expire_unclaimed_takes_down_only_expired_drafts` |

## Save + collections

| Feature | Spec | Status |
|---|---|---|
| Signed-out Save → bounce to sign-in | [`10-save-signed-out`](../e2e/tests/10-save-signed-out.spec.ts) | ✅ |
| Signed-in Save modal — toggle + inline create | [`12-save-signed-in`](../e2e/tests/12-save-signed-in.spec.ts) | ✅ |
| `/collections` index (signed-in) | [`14-collections-signed-in`](../e2e/tests/14-collections-signed-in.spec.ts) | ✅ |
| Save modal membership awareness (T-029) | [`15-save-membership-signed-in`](../e2e/tests/15-save-membership-signed-in.spec.ts) | ✅ |
| Public share via `/c/[share_id]` (T-053) | [`24-collection-share-signed-in`](../e2e/tests/24-collection-share-signed-in.spec.ts) | ✅ |

## Follow + notifications

| Feature | Spec | Status |
|---|---|---|
| Signed-in follow toggle + persistence (T-052) | [`25-follow-signed-in`](../e2e/tests/25-follow-signed-in.spec.ts) | ✅ |
| Anon-pending-follow queue → replay after sign-in (T-052c) | [`45-follow-anon-queue`](../e2e/tests/45-follow-anon-queue.spec.ts) | ✅ mid-test Clerk sign-up; ~30s per run |
| Notification prefs read + toggle round-trip (T-068) | [`26-notification-prefs-signed-in`](../e2e/tests/26-notification-prefs-signed-in.spec.ts) | ✅ |
| One-click unsubscribe `/u/confirm` — bogus + missing token error copy | [`27-unsubscribe-token`](../e2e/tests/27-unsubscribe-token.spec.ts) | ✅ |
| Valid unsubscribe token → prefs flipped off | — | 🚫 needs token minted by API in-test; covered by Rust integration + smoke |
| New-works digest actually sends (T-052b) | — | 🚫 cron-driven; smoke-tier |

## Anon → signed-in bridge

| Feature | Spec | Status |
|---|---|---|
| `POST /api/me/merge-anonymous` fires once + marker set (T-033) | [`23-anon-merge-signed-in`](../e2e/tests/23-anon-merge-signed-in.spec.ts) | ✅ |
| Anon events attributed to user on sign-in (T-050.4) | — | 🟡 Rust integration covers the join; browser side not asserted |

## Studio (artist-side)

**Artist fixture:** `artist.setup.ts` mints a fresh Clerk user AND
drives them through the onboarding wizard end-to-end, producing a
user with an `artists.user_id` link. Metadata (email, display name,
slug) persists to `e2e/.auth/artist-meta.json` so downstream specs
can reach the fixture's public artist page. The `chromium-artist`
project picks up `*artist-signed-in*.spec.ts`.

**Test-fixture insert seam:** two direct-DB POSTs at
`/v1/testfixtures/artwork` + `/v1/testfixtures/inquiry`, wrapped by
`e2e/lib/fixtures.ts` (`createArtwork` + `createInquiry`).
Guarded by `WANDER_TEST_FIXTURES_ENABLED=1` — routes never register
in prod. Skip auth, moderation, embedding — lets specs seed world
state under the fixture artist without driving through Jina + S3 +
Clerk image-upload paths. Used by specs 49–51.

| Feature | Spec | Status |
|---|---|---|
| `/studio/settings` auto-provisions artist row (T-012 P1) | [`17-studio-settings-signed-in`](../e2e/tests/17-studio-settings-signed-in.spec.ts) | ✅ |
| `/studio/settings` bio edit persists across reload | [`47-studio-settings-edit-artist-signed-in`](../e2e/tests/47-studio-settings-edit-artist-signed-in.spec.ts) | ✅ |
| Onboarding review-step shows "View your profile" for already-active artist | [`48-onboarding-review-active-artist-signed-in`](../e2e/tests/48-onboarding-review-active-artist-signed-in.spec.ts) | ✅ |
| `/studio` portfolio for a fresh Clerk user (T-011 P3) | [`18-studio-portfolio-signed-in`](../e2e/tests/18-studio-portfolio-signed-in.spec.ts) | ✅ |
| Onboarding wizard identity step (T-012 P1) | [`21-onboarding-signed-in`](../e2e/tests/21-onboarding-signed-in.spec.ts) | 🟡 identity step only; steps 2–5 not covered |
| Onboarding — individual vs gallery entity-type toggle (T-085) | — | ⏳ small extension of spec 21; assert toggle renders + gallery branch changes label copy |
| Public artist page — "Gallery" chip for `entity_type='gallery'` (T-085) | — | ⏳ needs a gallery-type fixture artist (via testfixtures seam or artist.setup with a flag) |
| `/studio/series` non-artist redirects to onboarding (T-058.2) | [`28-studio-series-signed-in`](../e2e/tests/28-studio-series-signed-in.spec.ts) | ✅ |
| Studio sidebar nav (2026-07-01 UX rewrite) | [`46-studio-sidebar-artist-signed-in`](../e2e/tests/46-studio-sidebar-artist-signed-in.spec.ts) | ✅ 4 nav items + aria-current follows route (uses artist fixture) |
| Artwork edit modal — URL-driven lifecycle (`?id=<uuid>`) | [`50-studio-artwork-modal-artist-signed-in`](../e2e/tests/50-studio-artwork-modal-artist-signed-in.spec.ts) | ✅ modal opens on direct nav, Escape strips param |
| Series edit modal — URL-driven lifecycle (T-058.2) | — | ⏳ same shape as spec 50; add once we're actively touching /studio/series |
| Studio → public artist page link (2026-07-01) | — | 🚫 single link, low breakage risk |
| Publish nudge on incomplete draft (T-070) | [`51-publish-nudge-artist-signed-in`](../e2e/tests/51-publish-nudge-artist-signed-in.spec.ts) | ✅ draft → published without dimensions + medium_category fires the confirm dialog |
| Bulk image upload (T-011 P5) | — | 🚫 requires real upload pipeline + Jina stub |
| Shop import `/studio/import` (T-095) | — | ⏳ needs a stub shop: point the API's fetcher at a fixture Big Cartel feed (testfixtures seam). Assert: sidebar "Import" link; empty URL → FieldError; Check → preview count + samples; Import without the rights box → FieldError; Import → toast + progress → "Publish imported works" → works appear on the public page. Fetch/parse/job logic covered by `api/crates/api-search/tests/shop_import_test.rs` |
| Gallery artist credit — "by X · at Gallery" on cards + artwork page; Artist field in the edit modal for gallery pages (T-095) | — | ⏳ needs a gallery-type fixture artist (same gap as the T-085 chip row); assert the credit line and that the field only shows for galleries |
| Long profile: "Show more" on `/artists/[slug]` and `/preview/<token>` loads 48 more works; gallery pages show artist chips that narrow the grid; work count beside "Works" (T-095) | — | ⏳ needs a fixture artist with 25+ published works (and a gallery with 2+ credited artists): assert 24 cards, click "Show more" → more cards + "Showing N of M"; click an artist chip → only that artist's cards, "All" restores. API side covered by `artist_test.rs::long_profiles_page_through_every_work` and `drafts_test.rs::preview_link_pages_through_a_large_draft` |
| Admin "New draft" form's Address field → the draft gets a map location (T-095) | — | ⏳ fold into the T-086 admin-drafts row above: fill Address, create, open "Edit in studio" → Settings lists the location as "Locating…". API side covered by `drafts_test.rs::draft_address_becomes_a_location` |
| "Publish your page" on `/studio` and `/studio/settings` for a page that was never public (claimed draft or unfinished sign-up); terms box only if not yet accepted; settings hides "Unpublish" until then (T-096) | — | ⏳ fold into the T-086 claim flow: after claiming, `/studio` shows the banner, Settings has no visibility toggle; click "Publish your page" → toast "Your page is live.", banner gone, works on the public page. API side covered by `studio_test.rs::unpublished_pages_publish_only_with_the_terms` |
| Gallery "Artist order" on `/studio/settings`: move artists up/down/top, save → public chips follow (T-096) | — | ⏳ needs the gallery fixture with 2+ credited artists (same gap as the chip row above): move the last artist to the top, "Save order" → toast; public page's first chip after "All" is that artist. API side covered by `artist_test.rs::gallery_owners_order_their_artists` |

## Admin (T-083 / T-084)

**Admin fixture:** `admin.setup.ts` signs up a fresh Clerk user whose
email ends with `-admin+clerk_test@example.com`. `is_seeded_admin_email`
matches that suffix against `WANDER_ADMIN_EMAIL_ALLOWLIST` (set to
`-admin+clerk_test@example.com` in `scripts/dev.sh` +
`.github/workflows/e2e.yml`), so the user is auto-promoted on first
authenticated request. Storage state lives in `e2e/.auth/admin.json`;
the `chromium-admin` project consumes it and picks up
`*-admin-signed-in.spec.ts`.

| Feature | Spec | Status |
|---|---|---|
| Non-admin visits `/admin` → 404 | [`34-admin-blocked-signed-in`](../e2e/tests/34-admin-blocked-signed-in.spec.ts) | ✅ |
| Admin sees `/admin` index tiles + queue links (T-083) | [`32-admin-index-admin-signed-in`](../e2e/tests/32-admin-index-admin-signed-in.spec.ts) | ✅ |
| `/admin/stats` renders tiles + funnel (T-084.1) | [`33-admin-stats-admin-signed-in`](../e2e/tests/33-admin-stats-admin-signed-in.spec.ts) | ✅ |
| Admin approve pending artist → row leaves pending queue (T-083) | [`35-admin-artists-approve-admin-signed-in`](../e2e/tests/35-admin-artists-approve-admin-signed-in.spec.ts) | ✅ mutates seed's `dora-pending`; local re-run needs seed reset |
| Admin override rejected image → row leaves rejected queue (T-083.3) | [`36-admin-images-override-admin-signed-in`](../e2e/tests/36-admin-images-override-admin-signed-in.spec.ts) | ✅ mutates seed's Carmen-linocut rejected row |
| `/admin/audit-log` renders (T-083.5) | [`37-admin-audit-log-admin-signed-in`](../e2e/tests/37-admin-audit-log-admin-signed-in.spec.ts) | ✅ tolerant of empty/non-empty state so spec ordering doesn't matter |
| Admin banner on non-active artist page (T-084.2) | [`38-admin-artist-banner-admin-signed-in`](../e2e/tests/38-admin-artist-banner-admin-signed-in.spec.ts) | ✅ uses seed's `edith-paused` |
| Non-admin visitor to non-active artist → 404 (T-084.2 inverse) | [`39-artist-non-active-blocked-signed-in`](../e2e/tests/39-artist-non-active-blocked-signed-in.spec.ts) | ✅ |
| Admin decline pending artist (confirm-dialog path) | [`40-admin-artists-decline-admin-signed-in`](../e2e/tests/40-admin-artists-decline-admin-signed-in.spec.ts) | ✅ uses seed's `franz-pending` |
| Admin pause / unpause round-trip | [`41-admin-artists-pause-admin-signed-in`](../e2e/tests/41-admin-artists-pause-admin-signed-in.spec.ts) | ✅ uses seed's `greta-active` |
| Admin creates a draft page, edits it in the studio, mints a private link (T-086) | — | ⏳ assert: `/admin/drafts` form refuses submit without a consent note; with one, the row appears as "Draft"; "Edit in studio" lands on `/studio` with the "editing the draft page" banner; "Done editing" returns to `/admin/drafts`; "Create private link" shows a `/preview/<64 hex>` URL once |
| Visitor opens `/preview/<token>` → sees the draft + Claim / Remove; Remove → "link no longer works" (T-086) | — | ⏳ needs a live token: mint one in the admin spec above (or add a `testfixtures` route). Also assert the page carries `noindex` |
| Visitor on `/preview/<token>` sees the map (no "See on full map" link) and clicks a work → `/preview/<token>/artworks/<id>` shows its details with "Back to the example page"; another draft's artwork id → "link no longer works" (T-086) | — | ⏳ same live-token setup as the row above. API side covered by `drafts_test.rs::preview_link_opens_the_drafts_own_artworks_only` |
| Admin opens a preview → sees a note instead of Claim (T-086) | — | ⏳ admin storage state; assert no "Claim this page" button. API side covered by `drafts_test.rs::admins_cannot_claim_a_preview` |
| Admin "Assign to account" on `/admin/drafts` → row shows Claimed + owner email; refusal for an unknown email shows inline (T-086) | — | ⏳ needs a second signed-up user's email; API side covered by `drafts_test.rs` assign tests |
| Signed-in visitor claims a preview → lands in `/studio`, page still unpublished (T-086) | — | ⏳ use a fresh non-artist user; then assert `/artists/<slug>` 404s until they publish. API side covered by `drafts_test.rs` |

## Marketplace — direct sales (M-01..M-11)

Backend is covered at Tier 1 (`stripe_webhook_test`, `marketplace_buy_test`,
`studio_orders_test`, `admin_orders_test` + `core::stripe` unit tests).
M-10 landed the test-fixtures seam (`enable-payouts`, `make-sellable`,
`order`) + the specs that run without Stripe. Two flows still need the
live Stripe test-mode loop (`stripe listen` + a Connect account that's
**completed** onboarding) — they're written but skipped behind
`STRIPE_E2E`, since the fixture's fake `acct_test_fixture` /
`pi_test_*` can't take a real destination charge or refund.

| Feature | Spec | Status |
|---|---|---|
| Buy button shows on a purchasable artwork, hidden otherwise (M-05) | [`52-buy-button`](../e2e/tests/52-buy-button-artist-signed-in.spec.ts) | ✅ fixtures `enable-payouts` + `make-sellable`; asserts Buy vs Inquire-only. |
| Buy flow: shipping form → Stripe Checkout → `/orders/[id]` confirmation (M-05) | [`55-buy-happy-path`](../e2e/tests/55-buy-happy-path-signed-in.spec.ts) | ⏳ full flow written (form-fill → checkout redirect → test-card → confirmation), skipped behind `STRIPE_E2E` — needs an onboarded Connect account (`STRIPE_E2E_ARTIST_SLUG`) + `stripe listen`. |
| Buy page gates: signed-out → `/sign-in`, not-purchasable → back to artwork (M-05) | — | ⏳ Deep-link `/artworks/[id]/buy` while signed-out and for a non-purchasable work. |
| Order confirmation renders status-aware copy (M-05) | — | ⏳ folded into `55-buy-happy-path`; ownership 404 is Tier-1 tested in `marketplace_buy_test`. |
| Studio: artist enables direct sales via Stripe onboarding (M-01/M-06) | — | ⏳ `/studio/settings/payouts` + `EnableSalesButton` built; the onboarding *redirect* needs Stripe. `payout_status` Tier-1 tested in `studio_orders_test`. |
| Studio: payouts page in-progress copy — "Finish setting up" vs "Stripe is reviewing" (M-06) | — | ⏳ driven by `details_due`, a live Stripe requirements lookup, so only reachable with a real half-onboarded Connect account. Assert: account with `currently_due` → "Finish setting up"; all submitted → "Stripe is reviewing your details". Null (no key) path Tier-1 tested in `studio_orders_test`; parsing unit-tested in `core::stripe`. |
| Admin: order detail shows the Stripe fee line + mode-correct "Open in Stripe" link (M-08) | — | ⏳ fold into `56-admin-refund`: assert "Stripe fee (Wander)" row ("Pending" when null) and the dashboard link has `/test/` under a test key. URL choice unit-tested in `admin::orders`. |
| Studio: mark order shipped (M-06) | [`53-studio-mark-shipped`](../e2e/tests/53-studio-mark-shipped-artist-signed-in.spec.ts) | ✅ seeds a paid order via fixture, fills tracking, asserts the success toast. |
| Admin: refund an order + dispute banner (M-08) | [`56-admin-refund`](../e2e/tests/56-admin-refund-admin-signed-in.spec.ts) | ⏳ refund flow written (reason picker → confirm → success toast), skipped behind `STRIPE_E2E` — refund calls Stripe on a real charge (`STRIPE_E2E_ORDER_ID`). List/detail/gates Tier-1 tested in `admin_orders_test`. |
| Studio: Selling section — original vs limited edition, sold-elsewhere count, shipping weight (T-090) | — | ⏳ API Tier-1 tested in `editions_test` (fields, guards, sold-out derivation). E2E: open `/studio?id=<seeded>`, pick Limited edition, set 5 + 2 sold elsewhere + 1.5 kg, save → toast; reopen shows the values; sold-elsewhere > size shows the FieldError. |
| Artwork page shows "Limited edition of N · X left" / "Sold out" (T-090) | — | ⏳ assert the Edition row for an edition fixture; originals show no row. `editions_remaining` Tier-1 tested in `editions_test`. |
| Buy form: UK-only note; sold-out / on-hold refusal shown inline (T-090) | — | ⏳ refusal needs a held or sold-out work — fixture an edition at capacity, submit, assert "sold out" in the form alert. Hold + refusal rules Tier-1 tested via `orders::reserve` in `editions_test`. |
| Buyer order history `/orders` (M-11) | [`54-buyer-orders`](../e2e/tests/54-buyer-orders-signed-in.spec.ts) | ✅ seeds an order for the signed-in buyer, asserts it lists with a link. |

## OG cards + metadata (T-051)

| Feature | Spec | Status |
|---|---|---|
| Artwork OG image renders at expected URL | [`30-og-cards`](../e2e/tests/30-og-cards.spec.ts) | ✅ meta URL emitted + fetch returns image/* |
| Artist OG image renders | [`30-og-cards`](../e2e/tests/30-og-cards.spec.ts) | ✅ same for `/artists/[slug]` |
| Public-collection page + OG image | [`44-public-collection-og`](../e2e/tests/44-public-collection-og.spec.ts) | ✅ uses seed's `test-share-alice` public collection |
| `/robots.txt` disallows `/search` param space + authed routes | [`57-robots`](../e2e/tests/57-robots.spec.ts) | ✅ asserts `/search` disallowed, content routes still crawlable |
| `/sitemap.xml` lists canonical content routes | [`58-sitemap`](../e2e/tests/58-sitemap.spec.ts) | ✅ valid XML, static routes present, no `/search` |
| `/search` is `noindex` (defence in depth over robots disallow) | [`58-sitemap`](../e2e/tests/58-sitemap.spec.ts) | ✅ asserts `<meta name="robots" content="noindex…">` |

## Prod smoke (T-075)

Prod smoke lives in `web/scripts/smoke.ts`, is read-only, and runs
against a live env. It's a separate discipline from local Playwright
and isn't tracked in this register.

---

## Editing this file

- **On shipping a new user-visible feature**: add a row. If you didn't
  write a spec for it, mark ⏳ (or 🚫 with a one-line reason). Empty
  cells are not allowed.
- **On writing a new spec**: mark the row ✅ and link the spec.
- **On finding a legitimate reason not to E2E-test something**: change
  the status to 🚫 and write the reason. Not writing a spec because
  it's tedious is a ⏳, not a 🚫.
- Keep spec counts in [`TESTING.md`](../TESTING.md) → "Acceptance"
  in sync when you land a batch.
