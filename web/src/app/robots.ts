import type { MetadataRoute } from "next";

/**
 * `/robots.txt` for wander.gallery.
 *
 * `/search` carries an unbounded faceted param space
 * (`?artist=&location=&map=&bbox=`); crawlers enumerating it drove a
 * search-render fan-out into the Rust API and Neon with zero real
 * users. Disallowing the whole path stops compliant bots at source —
 * the SEO value lives in the content routes (`/artists/[slug]`,
 * `/collections/[id]`, `/neighborhoods/[slug]`), which stay crawlable.
 * robots.txt is advisory, so this is paired with a WAF user-agent
 * block for the bots that ignore it.
 *
 * `/preview` (T-086) holds private, token-gated draft pages that must
 * never be indexed; the page also sets `noindex`.
 *
 * `meta-externalagent` (Meta's AI-training crawler) is disallowed
 * site-wide (T-092): it drove ~24k JS-rendered loads in two days and
 * kept Neon awake. It's also WAF-blocked; this tells it politely.
 * Meta link previews (`facebookexternalhit`) are unaffected.
 * `ElevenlabsCrawler` (T-092, 2026-12-06) gets the same treatment:
 * ~1.9k artwork-page loads in three days. `GoogleOther` (2026-12-16)
 * likewise; it isn't the Search crawler, so indexing is unaffected.
 *
 * The authed routes are hygiene, not cost: they redirect to Clerk
 * sign-in, so disallowing them just keeps sign-in pages out of the
 * index and saves crawlers a wasted redirect render.
 */
export default function robots(): MetadataRoute.Robots {
  return {
    rules: [
      {
        userAgent: "*",
        allow: "/",
        disallow: [
          "/search",
          "/admin",
          "/studio",
          "/me",
          "/orders",
          "/onboarding",
          // T-086 — private draft previews; also `noindex` on the page.
          "/preview",
        ],
      },
      // T-092 — Meta's AI-training crawler; also blocked at the WAF.
      { userAgent: "meta-externalagent", disallow: "/" },
      // T-092 — ElevenLabs' crawler; also blocked at the WAF.
      { userAgent: "ElevenlabsCrawler", disallow: "/" },
      // T-092 — Google's general-purpose crawler (research / product
      // fetches, not Search indexing): ~4k page loads on 2026-12-13,
      // keeping Neon awake all day. Googlebot is unaffected.
      { userAgent: "GoogleOther", disallow: "/" },
    ],
    sitemap: "https://wander.gallery/sitemap.xml",
  };
}
