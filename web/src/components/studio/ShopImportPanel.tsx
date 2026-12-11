"use client";

/**
 * T-095 — the `/studio/import` panel.
 *
 * Two halves:
 *   - Connected shop (when there is one): where it is, the daily-sync
 *     switch, the latest import's progress, a "Publish imported works"
 *     button for drafts, and Disconnect.
 *   - The address form: paste a shop or website → Check → preview of
 *     what we found → options + rights confirmation → Import.
 *
 * Progress: imports run in the jobs queue, so while the latest run is
 * queued/running we poll `loadShopStatus` every few seconds. The poll
 * stops as soon as the run finishes.
 */

import { useCallback, useEffect, useState, useTransition, type FormEvent } from "react";
import { useRouter } from "next/navigation";
import { toast } from "sonner";
import {
  disconnectShop,
  importShop,
  loadShopStatus,
  previewShop,
  publishShopDrafts,
  setShopSync,
} from "@/app/actions/studio";
import type { ShopPreview, ShopStatus } from "@/lib/api";
import { formatPrice } from "@/lib/format";
import { useConfirm } from "@/components/ui/ConfirmDialog";
import { FieldError } from "@/components/ui/FieldError";
import { toUserMessage } from "@/lib/reportError";

const POLL_MS = 3000;

export function ShopImportPanel({
  initial,
  isGallery,
}: {
  initial: ShopStatus | null;
  isGallery: boolean;
}) {
  const [status, setStatus] = useState<ShopStatus | null>(initial);
  const running =
    status?.latest_run?.status === "queued" || status?.latest_run?.status === "running";

  const refresh = useCallback(async () => {
    try {
      const next = await loadShopStatus();
      setStatus(next);
    } catch (err) {
      toUserMessage(err, "", { surface: "studio-import", call: "poll" });
    }
  }, []);

  useEffect(() => {
    if (!running) return;
    const t = setInterval(refresh, POLL_MS);
    return () => clearInterval(t);
  }, [running, refresh]);

  return (
    <div className="space-y-10">
      {status?.source && <ConnectedShop status={status} onChanged={refresh} />}
      <ImportForm
        isGallery={isGallery}
        connectedUrl={status?.source?.shop_url ?? null}
        busy={running}
        onStarted={refresh}
      />
    </div>
  );
}

// ── Connected shop ──────────────────────────────────────────────────────

function ConnectedShop({ status, onChanged }: { status: ShopStatus; onChanged: () => Promise<void> }) {
  const source = status.source!;
  const run = status.latest_run;
  const router = useRouter();
  const confirm = useConfirm();
  const [pending, startTransition] = useTransition();

  const done = run ? run.created + run.updated + run.unchanged + run.skipped + run.failed : 0;
  const running = run?.status === "queued" || run?.status === "running";

  function toggleSync(next: boolean) {
    startTransition(async () => {
      try {
        const res = await setShopSync(next);
        if (!res.ok) {
          toast.error(res.message);
          return;
        }
        toast.success(next ? "Daily sync on" : "Daily sync off");
        await onChanged();
      } catch (err) {
        toast.error(toUserMessage(err, "Couldn't change the sync setting.", { surface: "studio-import" }));
      }
    });
  }

  function publish() {
    startTransition(async () => {
      try {
        const res = await publishShopDrafts();
        if (!res.ok) {
          toast.error(res.message);
          return;
        }
        toast.success(
          res.value.published === 1 ? "1 work published" : `${res.value.published} works published`,
        );
        await onChanged();
        router.refresh();
      } catch (err) {
        toast.error(toUserMessage(err, "Couldn't publish the works.", { surface: "studio-import" }));
      }
    });
  }

  async function disconnect() {
    const ok = await confirm({
      title: "Disconnect this shop?",
      description:
        "Works you've already imported stay on your page. They just stop updating from the shop.",
      confirmLabel: "Disconnect",
      destructive: true,
    });
    if (!ok) return;
    startTransition(async () => {
      try {
        const res = await disconnectShop();
        if (!res.ok) {
          toast.error(res.message);
          return;
        }
        toast.success("Shop disconnected");
        await onChanged();
      } catch (err) {
        toast.error(toUserMessage(err, "Couldn't disconnect the shop.", { surface: "studio-import" }));
      }
    });
  }

  return (
    <section className="border border-border p-5 space-y-4" aria-label="Connected shop">
      <div className="flex items-start justify-between gap-4">
        <div className="min-w-0">
          <p className="text-xs uppercase tracking-wide text-muted">Connected shop</p>
          <a
            href={source.shop_url}
            target="_blank"
            rel="noreferrer"
            className="text-sm underline underline-offset-2 break-all"
          >
            {source.shop_url}
          </a>
          {source.last_synced_at && (
            <p className="text-xs text-muted mt-1">
              Last read {new Date(source.last_synced_at).toLocaleString("en-GB")}
            </p>
          )}
        </div>
        <button
          type="button"
          onClick={disconnect}
          disabled={pending}
          className="text-xs border border-border px-2 py-1 hover:bg-surface disabled:opacity-50 shrink-0"
        >
          Disconnect
        </button>
      </div>

      <label className="flex items-start gap-2 text-sm">
        <input
          type="checkbox"
          checked={source.sync_enabled}
          disabled={pending}
          onChange={(e) => toggleSync(e.target.checked)}
          className="mt-1"
        />
        <span>
          Keep in sync daily
          <span className="block text-xs text-muted">
            Prices and sold status follow the shop. New listings come in as drafts; listings
            removed from the shop are archived here. Your own edits to titles and descriptions
            are kept.
          </span>
        </span>
      </label>

      {run && (
        <div className="text-sm" aria-live="polite">
          {running ? (
            <p>
              Importing… {done} of {run.total || "?"} done
            </p>
          ) : run.status === "failed" ? (
            <p className="text-red-600">The last import didn&apos;t finish: {run.error}</p>
          ) : (
            <p>
              Last import: {run.created} new, {run.updated} updated
              {run.unchanged ? `, ${run.unchanged} unchanged` : ""}
              {run.skipped ? `, ${run.skipped} skipped` : ""}
              {run.failed ? `, ${run.failed} couldn't be imported` : ""}.
            </p>
          )}
          {status.failures.length > 0 && (
            <details className="mt-2 text-xs text-muted">
              <summary className="cursor-pointer">What didn&apos;t come in</summary>
              <ul className="mt-2 space-y-1">
                {status.failures.map((f, i) => (
                  <li key={i}>
                    {f.name ?? "Untitled"}: {f.error ?? "unknown error"}
                  </li>
                ))}
              </ul>
            </details>
          )}
        </div>
      )}

      {status.draft_count > 0 && !running && (
        <div className="flex items-center justify-between gap-4 border-t border-border pt-4">
          <p className="text-sm">
            {status.draft_count === 1
              ? "1 imported work is a draft."
              : `${status.draft_count} imported works are drafts.`}{" "}
            <span className="text-muted">Check them in your portfolio, then publish.</span>
          </p>
          <button
            type="button"
            onClick={publish}
            disabled={pending}
            className="text-sm px-3 py-1.5 bg-foreground text-background disabled:opacity-50 shrink-0"
          >
            {pending ? "Publishing…" : "Publish imported works"}
          </button>
        </div>
      )}
    </section>
  );
}

// ── Address → preview → import ──────────────────────────────────────────

function ImportForm({
  isGallery,
  connectedUrl,
  busy,
  onStarted,
}: {
  isGallery: boolean;
  connectedUrl: string | null;
  busy: boolean;
  onStarted: () => Promise<void>;
}) {
  const [url, setUrl] = useState(connectedUrl ?? "");
  const [urlError, setUrlError] = useState<string | null>(null);
  const [preview, setPreview] = useState<ShopPreview | null>(null);
  const [syncEnabled, setSyncEnabled] = useState(true);
  const [publish, setPublish] = useState(false);
  const [rights, setRights] = useState(false);
  const [rightsError, setRightsError] = useState<string | null>(null);
  const [checking, startCheck] = useTransition();
  const [importing, startImport] = useTransition();

  function onCheck(e: FormEvent) {
    e.preventDefault();
    if (!url.trim()) {
      setUrlError("Enter your shop's address.");
      return;
    }
    setUrlError(null);
    setPreview(null);
    startCheck(async () => {
      try {
        const res = await previewShop(url.trim());
        if (!res.ok) {
          setUrlError(res.message);
          return;
        }
        setPreview(res.value);
      } catch (err) {
        setUrlError(toUserMessage(err, "Couldn't read that shop. Try again in a moment.", { surface: "studio-import", call: "preview" }));
      }
    });
  }

  function onImport() {
    if (!preview) return;
    if (!rights) {
      setRightsError("Please confirm you can list these works.");
      return;
    }
    setRightsError(null);
    startImport(async () => {
      try {
        const res = await importShop({
          url: preview.shop_url,
          rights_confirmed: true,
          sync_enabled: syncEnabled,
          publish,
        });
        if (!res.ok) {
          toast.error(res.message);
          return;
        }
        toast.success(`Import started: ${preview.product_count} listings on the way`);
        setPreview(null);
        setRights(false);
        await onStarted();
      } catch (err) {
        toast.error(toUserMessage(err, "Couldn't start the import.", { surface: "studio-import", call: "import" }));
      }
    });
  }

  return (
    <section aria-label={connectedUrl ? "Import again" : "Import from a shop"} className="space-y-6">
      <form onSubmit={onCheck} className="space-y-2">
        <label htmlFor="shop-url" className="block text-sm font-medium">
          {connectedUrl ? "Import again, or from a different shop" : "Your shop or website address"}
        </label>
        <p className="text-xs text-muted">
          Big Cartel, Shopify and WooCommerce shops work, or a website that links to one.
        </p>
        <div className="flex gap-2">
          <input
            id="shop-url"
            type="text"
            inputMode="url"
            value={url}
            onChange={(e) => {
              setUrl(e.target.value);
              if (urlError) setUrlError(null);
            }}
            placeholder="yourshop.bigcartel.com"
            className="flex-1 bg-background border border-border px-3 py-2 text-sm focus:outline-none focus:border-foreground"
          />
          <button
            type="submit"
            disabled={checking || busy}
            className="text-sm border border-border px-3 py-1.5 hover:bg-surface disabled:opacity-50"
          >
            {checking ? "Checking…" : "Check"}
          </button>
        </div>
        <FieldError message={urlError} />
        {busy && <p className="text-xs text-muted">An import is running. You can check again when it finishes.</p>}
      </form>

      {preview && (
        <div className="border border-border p-5 space-y-5">
          <div>
            <p className="text-sm">
              Found a {preview.platform_label} shop with{" "}
              <strong>{preview.product_count}</strong>{" "}
              {preview.product_count === 1 ? "listing" : "listings"}
              {preview.sold_out_count > 0 && ` (${preview.sold_out_count} sold)`}.
            </p>
            {preview.truncated && (
              <p className="text-xs text-muted mt-1">
                That&apos;s more than we import in one go; we&apos;ll bring in the first {preview.product_count}.
              </p>
            )}
            {preview.without_images > 0 && (
              <p className="text-xs text-muted mt-1">
                {preview.without_images} without a picture will be skipped.
              </p>
            )}
            <p className="text-xs text-muted mt-1">
              Books, gift cards and merchandise are skipped.
              {preview.credits_artists && " Each work is credited to its artist where the listing names one."}
            </p>
          </div>

          {preview.samples.length > 0 && (
            <ul className="grid grid-cols-2 sm:grid-cols-4 gap-4" aria-label="Examples">
              {preview.samples.map((s, i) => (
                <li key={i} className="text-xs">
                  {s.image_url ? (
                    // eslint-disable-next-line @next/next/no-img-element
                    <img
                      src={s.image_url}
                      alt={s.title}
                      loading="lazy"
                      className="w-full aspect-square object-cover bg-surface border border-border"
                    />
                  ) : (
                    <div className="w-full aspect-square bg-border" />
                  )}
                  <p className="mt-1 font-serif text-sm truncate">{s.title}</p>
                  {isGallery && (
                    <p className="text-muted truncate">{s.creator_name ?? "Artist not found"}</p>
                  )}
                  <p className="text-muted">
                    {s.sold_out
                      ? "Sold"
                      : (formatPrice(s.price_cents, s.currency) ?? "On inquiry")}
                    {s.year_created ? ` · ${s.year_created}` : ""}
                  </p>
                </li>
              ))}
            </ul>
          )}

          <div className="space-y-3">
            <label className="flex items-start gap-2 text-sm">
              <input
                type="checkbox"
                checked={syncEnabled}
                onChange={(e) => setSyncEnabled(e.target.checked)}
                className="mt-1"
              />
              <span>
                Keep in sync daily
                <span className="block text-xs text-muted">
                  Prices and sold status follow the shop, so a work sold there shows as sold here.
                </span>
              </span>
            </label>
            <label className="flex items-start gap-2 text-sm">
              <input
                type="checkbox"
                checked={publish}
                onChange={(e) => setPublish(e.target.checked)}
                className="mt-1"
              />
              <span>
                Publish straight away
                <span className="block text-xs text-muted">
                  Otherwise works come in as drafts, so you can check them before they go live.
                </span>
              </span>
            </label>
            <div>
              <label className="flex items-start gap-2 text-sm">
                <input
                  type="checkbox"
                  checked={rights}
                  onChange={(e) => {
                    setRights(e.target.checked);
                    if (rightsError) setRightsError(null);
                  }}
                  className="mt-1"
                />
                <span>
                  This is my shop, or I have the shop owner&apos;s permission to list these works on
                  Wander{isGallery ? ", and the artists are happy for them to be shown" : ""}.
                </span>
              </label>
              <FieldError message={rightsError} />
            </div>
          </div>

          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setPreview(null)}
              className="text-sm px-3 py-1.5 hover:bg-surface"
            >
              Cancel
            </button>
            <button
              type="button"
              onClick={onImport}
              disabled={importing || busy}
              className="text-sm px-3 py-1.5 bg-foreground text-background disabled:opacity-50"
            >
              {importing ? "Starting…" : `Import ${preview.product_count} ${preview.product_count === 1 ? "listing" : "listings"}`}
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
