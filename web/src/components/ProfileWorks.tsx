"use client";

/**
 * T-095 — the Works grid on an artist / gallery page and on a draft's
 * private preview. The page renders the first page server-side; this
 * adds "Show more" (48 at a time, through the API's cursor) and, on a
 * gallery page with several credited artists, a row of artist chips that
 * narrows the grid to one artist's works.
 *
 * "Show more" rather than infinite scroll: the footer stays reachable
 * and it works the same from a keyboard. The filter is local state, not
 * a URL param: it's a view of one page, not a place to link to.
 */

import { useRef, useState, useTransition } from "react";
import { toast } from "sonner";
import { ArtworkCard } from "@/components/ArtworkCard";
import { PreviewArtworkCard } from "@/components/PreviewArtworkCard";
import { loadArtistWorks, loadPreviewWorks } from "@/app/actions/works";
import type { ArtworkSummary, CreatorCount } from "@/lib/api";
import { reportError } from "@/lib/reportError";

export type WorksSource = { kind: "artist"; slug: string } | { kind: "preview"; token: string };

interface Props {
  source: WorksSource;
  initialItems: ArtworkSummary[];
  initialCursor: string | null;
  /** Every work on the page. */
  total: number;
  creators: CreatorCount[];
}

/** Artist chips shown before "All N artists". */
const CHIPS_FOLDED = 12;
const GRID = "grid grid-cols-2 md:grid-cols-3 lg:grid-cols-4 gap-6 md:gap-8";
const CHIP =
  "px-3 py-1 text-sm border transition-colors aria-pressed:bg-foreground aria-pressed:text-background aria-pressed:border-foreground";

export function ProfileWorks({ source, initialItems, initialCursor, total, creators }: Props) {
  const [items, setItems] = useState(initialItems);
  const [cursor, setCursor] = useState(initialCursor);
  const [creator, setCreator] = useState<string | null>(null);
  const [isPending, startTransition] = useTransition();
  // True while a filter change is loading (dims the grid); false while
  // "Show more" appends.
  const [replacing, setReplacing] = useState(false);
  const [allChips, setAllChips] = useState(false);
  // Drops a response that arrives after the visitor has picked another
  // artist.
  const request = useRef(0);

  function load(opts: { cursor: string | null; creator: string | null }, append: boolean) {
    const id = ++request.current;
    setReplacing(!append);
    startTransition(async () => {
      try {
        const page =
          source.kind === "artist"
            ? await loadArtistWorks(source.slug, opts)
            : await loadPreviewWorks(source.token, opts);
        if (id !== request.current) return;
        setItems((prev) => (append ? [...prev, ...page.items] : page.items));
        setCursor(page.next_cursor);
      } catch (err) {
        reportError(err, { surface: "profile-works", source: source.kind });
        toast.error("Couldn't load more works. Try again.");
      }
    });
  }

  function pick(next: string | null) {
    if (next === creator) return;
    setCreator(next);
    if (next === null) {
      // Back to the page as it first rendered.
      request.current++;
      setItems(initialItems);
      setCursor(initialCursor);
      return;
    }
    load({ cursor: null, creator: next }, false);
  }

  const shownTotal = creator
    ? (creators.find((c) => c.name === creator)?.count ?? items.length)
    : total;

  return (
    <div>
      {creators.length > 1 && (
        <div role="group" aria-label="Filter by artist" className="mb-8 flex flex-wrap gap-2">
          <button
            type="button"
            aria-pressed={creator === null}
            onClick={() => pick(null)}
            className={`${CHIP} border-border hover:border-foreground`}
          >
            All <span className="opacity-60">{total}</span>
          </button>
          {(allChips
            ? creators
            : creators.filter((c, i) => i < CHIPS_FOLDED || c.name === creator)
          ).map((c) => (
            <button
              key={c.name}
              type="button"
              aria-pressed={creator === c.name}
              onClick={() => pick(c.name)}
              className={`${CHIP} border-border hover:border-foreground`}
            >
              {c.name} <span className="opacity-60">{c.count}</span>
            </button>
          ))}
          {creators.length > CHIPS_FOLDED && (
            <button
              type="button"
              aria-expanded={allChips}
              onClick={() => setAllChips((v) => !v)}
              className="px-3 py-1 text-sm underline hover:no-underline"
            >
              {allChips ? "Fewer artists" : `All ${creators.length} artists`}
            </button>
          )}
        </div>
      )}

      <div className={`${GRID} ${isPending && replacing ? "opacity-60" : ""}`} aria-busy={isPending}>
        {items.map((a) =>
          source.kind === "artist" ? (
            <ArtworkCard key={a.id} artwork={a} />
          ) : (
            <PreviewArtworkCard key={a.id} artwork={a} token={source.token} />
          ),
        )}
      </div>

      {cursor && (
        <div className="mt-10 flex flex-col items-center gap-2">
          <button
            type="button"
            onClick={() => load({ cursor, creator }, true)}
            disabled={isPending}
            className="px-5 py-2 text-sm border border-foreground hover:bg-foreground hover:text-background disabled:opacity-50"
          >
            {isPending ? "Loading…" : "Show more"}
          </button>
          <p className="text-xs text-muted">
            Showing {items.length} of {shownTotal}
          </p>
        </div>
      )}
    </div>
  );
}
