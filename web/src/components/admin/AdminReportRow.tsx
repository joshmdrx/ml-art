"use client";

/**
 * T-093 — one row in the `/admin/reports` queue.
 *
 * Shows the report and its target, plus the actions the content policy
 * describes, each only when it applies:
 *   - Remove artwork / Restore artwork (artwork reports)
 *   - Pause / Unpause artist page
 *   - Suspend / Unsuspend the owner's account
 *   - Close the report as Actioned or Dismissed
 *
 * The note field doubles as the reason for remove / suspend (required)
 * and the resolution note. Confirm first, then start the transition
 * (never `await confirm()` inside `startTransition` — ui-patterns.md).
 */

import { useState, useTransition } from "react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { toast } from "sonner";
import { useConfirm } from "@/components/ui/ConfirmDialog";
import { FieldError } from "@/components/ui/FieldError";
import {
  removeArtworkAction,
  resolveReportAction,
  restoreArtworkAction,
  suspendUserAction,
  transitionArtist,
  unsuspendUserAction,
} from "@/app/actions/admin";
import { REPORT_REASONS } from "@/lib/policies";
import { toUserMessage } from "@/lib/reportError";
import type { AdminReportItem } from "@/lib/api";

function reasonLabel(value: string): string {
  return REPORT_REASONS.find((r) => r.value === value)?.label ?? value;
}

export function AdminReportRow({ report: r }: { report: AdminReportItem }) {
  const router = useRouter();
  const confirm = useConfirm();
  const [isPending, startTransition] = useTransition();
  const [note, setNote] = useState("");
  const [noteError, setNoteError] = useState<string | null>(null);
  const isOpen = r.status === "open";

  function run(label: string, fn: () => Promise<void>) {
    startTransition(async () => {
      try {
        await fn();
        toast.success(label);
        router.refresh();
      } catch (e) {
        toast.error(
          toUserMessage(e, `Couldn't complete: ${label.toLowerCase()}.`, {
            surface: "admin-reports",
            reportId: r.id,
          }),
        );
      }
    });
  }

  function requireNote(what: string): string | null {
    const n = note.trim();
    if (!n) {
      setNoteError(`Add a reason in the note first — it's recorded with the ${what}.`);
      return null;
    }
    setNoteError(null);
    return n;
  }

  async function confirmThen(
    opts: { title: string; description: string; confirmLabel: string; destructive?: boolean },
    label: string,
    fn: () => Promise<void>,
  ) {
    const ok = await confirm(opts);
    if (ok) run(label, fn);
  }

  async function onRemoveArtwork() {
    const reason = requireNote("removal");
    if (!reason) return;
    await confirmThen(
      {
        title: "Remove this artwork?",
        description:
          "It's archived and hidden everywhere, and the artist can't republish it until you restore it.",
        confirmLabel: "Remove artwork",
        destructive: true,
      },
      "Artwork removed",
      () => removeArtworkAction(r.target_id, reason),
    );
  }

  async function onSuspend() {
    if (!r.owner_user_id) return;
    const reason = requireNote("suspension");
    if (!reason) return;
    const ownerId = r.owner_user_id;
    await confirmThen(
      {
        title: `Suspend ${r.owner_email ?? "this account"}?`,
        description:
          "They can still sign in but can't upload, message, buy or edit anything, and their artist page is paused.",
        confirmLabel: "Suspend account",
        destructive: true,
      },
      "Account suspended",
      () => suspendUserAction(ownerId, reason),
    );
  }

  function onResolve(status: "actioned" | "dismissed") {
    run(status === "actioned" ? "Report closed as actioned" : "Report dismissed", () =>
      resolveReportAction(r.id, status, note.trim()),
    );
  }

  const artistId = r.artist_id;

  return (
    <li className="p-4 space-y-3">
      <div className="flex items-baseline justify-between gap-4 flex-wrap">
        <div className="min-w-0">
          <p className="text-xs text-muted">
            {reasonLabel(r.reason)} · {r.target_kind} ·{" "}
            {new Date(r.created_at).toLocaleString("en-GB")}
          </p>
          <p className="font-serif text-lg">
            {r.target_path ? (
              <Link href={r.target_path} className="hover:underline" target="_blank">
                {r.target_label ?? "(deleted)"}
              </Link>
            ) : (
              (r.target_label ?? "(deleted)")
            )}
          </p>
          <p className="text-xs text-muted">
            {r.artist_status && <>Page: {r.artist_status} · </>}
            {r.artwork_status && (
              <>
                Artwork: {r.artwork_status}
                {r.artwork_removed ? " (removed by Wander)" : ""} ·{" "}
              </>
            )}
            Owner: {r.owner_email ?? "unclaimed"}
            {r.owner_suspended ? " (suspended)" : ""}
          </p>
        </div>
        {!isOpen && (
          <span className="text-xs border border-border px-2 py-0.5">{r.status}</span>
        )}
      </div>

      <p className="text-sm whitespace-pre-wrap border-l-2 border-border pl-3">{r.details}</p>
      <p className="text-xs text-muted">
        From: {r.reporter_name ?? "anonymous"}
        {r.reporter_email && (
          <>
            {" "}
            &lt;
            <a href={`mailto:${r.reporter_email}`} className="underline">
              {r.reporter_email}
            </a>
            &gt;
          </>
        )}
        {r.good_faith_confirmed && " · good-faith statement confirmed"}
      </p>
      {r.resolution_note && (
        <p className="text-xs text-muted">Resolution: {r.resolution_note}</p>
      )}

      <div>
        <label className="block">
          <span className="text-xs text-muted">
            Note — the reason for a removal or suspension, and the resolution note
          </span>
          <textarea
            value={note}
            onChange={(e) => setNote(e.target.value)}
            rows={2}
            className="mt-1 w-full border border-border bg-background px-3 py-2 text-sm"
          />
        </label>
        <FieldError message={noteError} />
      </div>

      <div className="flex flex-wrap gap-2 text-sm">
        {r.target_kind === "artwork" && r.artwork_status !== null && (
          r.artwork_removed ? (
            <ActionButton
              disabled={isPending}
              onClick={() => run("Artwork restored", () => restoreArtworkAction(r.target_id))}
            >
              Restore artwork
            </ActionButton>
          ) : (
            <ActionButton disabled={isPending} onClick={onRemoveArtwork} destructive>
              Remove artwork
            </ActionButton>
          )
        )}
        {artistId && r.artist_status === "active" && (
          <ActionButton
            disabled={isPending}
            onClick={() =>
              confirmThen(
                {
                  title: "Pause this artist page?",
                  description: "The page and all its works go offline until unpaused.",
                  confirmLabel: "Pause page",
                  destructive: true,
                },
                "Artist page paused",
                async () => {
                  await transitionArtist(artistId, "pause");
                },
              )
            }
            destructive
          >
            Pause artist page
          </ActionButton>
        )}
        {artistId && r.artist_status === "paused" && (
          <ActionButton
            disabled={isPending}
            onClick={() =>
              run("Artist page unpaused", async () => {
                await transitionArtist(artistId, "unpause");
              })
            }
          >
            Unpause artist page
          </ActionButton>
        )}
        {r.owner_user_id &&
          (r.owner_suspended ? (
            <ActionButton
              disabled={isPending}
              onClick={() => {
                const id = r.owner_user_id as string;
                run("Account unsuspended", () => unsuspendUserAction(id));
              }}
            >
              Unsuspend account
            </ActionButton>
          ) : (
            <ActionButton disabled={isPending} onClick={onSuspend} destructive>
              Suspend account
            </ActionButton>
          ))}
        {isOpen && (
          <>
            <span className="grow" />
            <ActionButton disabled={isPending} onClick={() => onResolve("dismissed")}>
              Dismiss
            </ActionButton>
            <ActionButton disabled={isPending} onClick={() => onResolve("actioned")} primary>
              Close as actioned
            </ActionButton>
          </>
        )}
      </div>
    </li>
  );
}

function ActionButton({
  children,
  onClick,
  disabled,
  destructive,
  primary,
}: {
  children: React.ReactNode;
  onClick: () => void;
  disabled?: boolean;
  destructive?: boolean;
  primary?: boolean;
}) {
  const tone = primary
    ? "bg-foreground text-background border-foreground"
    : destructive
      ? "border-red-600 text-red-600 hover:bg-red-600 hover:text-white"
      : "border-border hover:bg-background";
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      className={`px-3 py-1.5 border text-sm disabled:opacity-40 ${tone}`}
    >
      {children}
    </button>
  );
}
