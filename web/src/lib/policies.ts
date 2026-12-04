/**
 * T-093 — policy versions shown on `/terms`, `/seller-terms` and
 * `/content-policy`, and sent with every acceptance checkbox.
 *
 * MUST match `api/crates/core/src/policies.rs` — the API refuses a
 * stale version with a 409 so nobody is recorded as accepting text they
 * never saw. When a policy changes: edit the page, bump the version here
 * AND in the Rust constant, and email signed-up users before it takes
 * effect (the terms promise that).
 */

export const TERMS_VERSION = "2026-11-27";
export const SELLER_TERMS_VERSION = "2026-11-27";
export const CONTENT_POLICY_VERSION = "2026-11-27";

/** Human date for "Last updated …" lines. */
export function policyDate(version: string): string {
  return new Date(`${version}T00:00:00Z`).toLocaleDateString("en-GB", {
    day: "numeric",
    month: "long",
    year: "numeric",
    timeZone: "UTC",
  });
}

/**
 * The business behind Wander, as UK e-commerce rules require the terms
 * to state. Sole trader (no company or VAT number), so those rows are
 * omitted; add them here if that changes.
 */
export const BUSINESS: {
  legalName: string;
  address: string;
  companyNumber?: string;
  vatNumber?: string;
  email: string;
} = {
  legalName: "Joshua Matthews, trading as Wander",
  address: "51 Eden Road, Beckenham BR3 4AS, United Kingdom",
  email: "info@wander.gallery",
};

export const REPORT_REASONS = [
  { value: "copyright", label: "Copyright — it's my work or I represent the owner" },
  { value: "not_their_work", label: "It isn't this artist's work" },
  { value: "impersonation", label: "Impersonation — pretending to be someone else" },
  { value: "ai_undisclosed", label: "AI-generated but not labelled" },
  { value: "illegal", label: "Illegal content" },
  { value: "offensive", label: "Hateful, harassing or explicit content" },
  { value: "other", label: "Something else" },
] as const;

export type ReportReason = (typeof REPORT_REASONS)[number]["value"];

/** Reasons that need a named, reachable reporter + good-faith statement
 * (mirrors `RIGHTS_REASONS` in `api-search/src/reports.rs`). */
export const RIGHTS_REASONS: readonly ReportReason[] = [
  "copyright",
  "not_their_work",
  "impersonation",
];
