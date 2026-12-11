"use server";

/**
 * T-095 — "Show more" and the artist filter on profile pages. Client
 * components can't call `lib/api` directly (Clerk's server-only module),
 * so `ProfileWorks` pages through these.
 */

import {
  getArtistWorks,
  getDraftPreviewWorks,
  type ArtworkSummary,
  type Paginated,
  type WorksPageOptions,
} from "@/lib/api";

export async function loadArtistWorks(
  slug: string,
  opts: WorksPageOptions,
): Promise<Paginated<ArtworkSummary>> {
  return getArtistWorks(slug, opts);
}

export async function loadPreviewWorks(
  token: string,
  opts: WorksPageOptions,
): Promise<Paginated<ArtworkSummary>> {
  return getDraftPreviewWorks(token, opts);
}
