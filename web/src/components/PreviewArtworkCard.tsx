import Link from "next/link";
import type { ArtworkSummary } from "@/lib/api";
import { formatPrice } from "@/lib/format";

/**
 * T-086 — one work on a private preview page. Same look as
 * `ArtworkCard`, linking to the private artwork page under the token
 * instead of `/artworks/[id]`. No "more like this" tray: it searches
 * published work, which a draft isn't part of.
 */
export function PreviewArtworkCard({
  artwork: a,
  token,
}: {
  artwork: ArtworkSummary;
  token: string;
}) {
  const href = `/preview/${token}/artworks/${a.id}`;
  const title = a.title ?? "Untitled";
  const by = a.creator_name || a.artist_name;
  const price = formatPrice(a.price_cents, a.currency);
  return (
    <div className="group">
      <Link
        href={href}
        aria-label={`${title} by ${by}`}
        className="block bg-surface border border-border overflow-hidden"
      >
        {a.primary_image_url ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={a.primary_image_url}
            alt={`${title} by ${by}`}
            loading="lazy"
            className="w-full h-auto block transition-opacity group-hover:opacity-95"
          />
        ) : (
          <div className="aspect-square bg-border" />
        )}
      </Link>
      <div className="mt-2 px-0.5 min-w-0">
        <p className="text-sm text-muted truncate">{by}</p>
        <Link href={href} className="text-sm font-serif hover:underline truncate block">
          {title}
        </Link>
        {price && <div className="text-xs text-muted mt-0.5">{price}</div>}
      </div>
    </div>
  );
}
