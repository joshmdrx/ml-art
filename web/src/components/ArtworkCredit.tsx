import Link from "next/link";
import type { ArtworkFull } from "@/lib/api";

/**
 * The "by …" line under an artwork's title. Shared by `/artworks/[id]`
 * and the private preview's artwork page (T-086).
 *
 * T-095 — on a gallery's page the work carries its own artist credit
 * (`creator_name`): "by Isabella Dyson · at GALLERY46". Otherwise the
 * page owner made it: "by Alice Test · London".
 */
export function ArtworkCredit({
  artwork,
  pageHref,
}: {
  artwork: ArtworkFull;
  /** Where the page-owner link goes (public page, or back to the preview). */
  pageHref: string;
}) {
  const ownerLink = (
    <Link href={pageHref} className="underline underline-offset-2 hover:no-underline">
      {artwork.artist.display_name}
    </Link>
  );
  if (artwork.creator_name) {
    return (
      <p className="mt-2 text-sm">
        by {artwork.creator_name}
        <span className="text-muted"> · at </span>
        {ownerLink}
        {artwork.artist.location && (
          <span className="text-muted"> · {artwork.artist.location}</span>
        )}
      </p>
    );
  }
  return (
    <p className="mt-2 text-sm">
      by {ownerLink}
      {artwork.artist.location && (
        <span className="text-muted"> · {artwork.artist.location}</span>
      )}
    </p>
  );
}

/** "Title by Name" for alt text, metadata and report labels. */
export function creditLabel(title: string | null, artistName: string, creatorName?: string | null): string {
  return `${title ?? "Untitled"} by ${creatorName || artistName}`;
}
