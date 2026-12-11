"use client";

/**
 * T-096 — "Artist order" on `/studio/settings` for galleries: the order
 * the artists a page credits appear in as filter buttons on the public
 * page. Move rows up or down, then save. Artists that join later (a new
 * shop listing, say) go after the saved ones, most works first.
 */

import { useState, useTransition } from "react";
import { toast } from "sonner";
import { saveCreatorOrder } from "@/app/actions/studio";
import type { CreatorCount } from "@/lib/api";
import { toUserMessage } from "@/lib/reportError";

interface Props {
  initial: CreatorCount[];
  slug: string;
}

export function CreatorOrderEditor({ initial, slug }: Props) {
  const [saved, setSaved] = useState(initial);
  const [rows, setRows] = useState(initial);
  const [isPending, startTransition] = useTransition();
  const dirty = rows.some((r, i) => r.name !== saved[i]?.name);

  function move(from: number, to: number) {
    if (to < 0 || to >= rows.length) return;
    setRows((prev) => {
      const next = [...prev];
      const [row] = next.splice(from, 1);
      next.splice(to, 0, row);
      return next;
    });
  }

  function onSave() {
    startTransition(async () => {
      try {
        const items = await saveCreatorOrder(
          rows.map((r) => r.name),
          slug,
        );
        setSaved(items);
        setRows(items);
        toast.success("Artist order saved.");
      } catch (e) {
        toast.error(
          toUserMessage(e, "Couldn't save the order. Try again.", {
            surface: "studio-creator-order",
          }),
        );
      }
    });
  }

  return (
    <section
      aria-labelledby="creator-order-heading"
      className="mt-12 border-t border-border pt-8"
    >
      <h2
        id="creator-order-heading"
        className="font-serif text-2xl tracking-tight"
      >
        Artist order
      </h2>
      <p className="mt-1 text-sm text-muted">
        The order your artists appear in on your page. New artists go at the
        end, most works first.
      </p>
      <ol className="mt-4 divide-y divide-border border border-border">
        {rows.map((r, i) => (
          <li key={r.name} className="flex items-center gap-3 px-3 py-2 text-sm">
            <span className="w-6 text-right text-muted tabular-nums">{i + 1}</span>
            <span className="flex-1">
              {r.name}{" "}
              <span className="text-muted">
                · {r.count} {r.count === 1 ? "work" : "works"}
              </span>
            </span>
            <button
              type="button"
              onClick={() => move(i, 0)}
              disabled={i === 0 || isPending}
              aria-label={`Move ${r.name} to the top`}
              className="px-2 py-1 text-xs border border-border hover:bg-surface disabled:opacity-30"
            >
              Top
            </button>
            <button
              type="button"
              onClick={() => move(i, i - 1)}
              disabled={i === 0 || isPending}
              aria-label={`Move ${r.name} up`}
              className="px-2 py-1 text-xs border border-border hover:bg-surface disabled:opacity-30"
            >
              ↑
            </button>
            <button
              type="button"
              onClick={() => move(i, i + 1)}
              disabled={i === rows.length - 1 || isPending}
              aria-label={`Move ${r.name} down`}
              className="px-2 py-1 text-xs border border-border hover:bg-surface disabled:opacity-30"
            >
              ↓
            </button>
          </li>
        ))}
      </ol>
      <div className="mt-4 flex items-center gap-3">
        <button
          type="button"
          onClick={onSave}
          disabled={!dirty || isPending}
          className="px-5 py-2 text-sm bg-foreground text-background disabled:opacity-50"
        >
          {isPending ? "Saving…" : "Save order"}
        </button>
        {dirty && !isPending && (
          <button
            type="button"
            onClick={() => setRows(saved)}
            className="text-sm text-muted hover:text-foreground"
          >
            Undo changes
          </button>
        )}
      </div>
    </section>
  );
}
