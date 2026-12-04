"use client";

/**
 * T-093 — "Report" link + dialog for artist pages and artworks.
 *
 * Anyone can report, signed in or not. Copyright / not-their-work /
 * impersonation reports are claims about someone's rights, so they need
 * a name, a reachable email and the good-faith statement (the API
 * enforces the same rule). The dialog closes on success with a toast,
 * per docs/ui-patterns.md; validation errors stay inline.
 *
 * This is the user-facing reporting mechanism the content policy
 * (`/content-policy`) points to.
 */

import * as Dialog from "@radix-ui/react-dialog";
import { useUser } from "@clerk/nextjs";
import Link from "next/link";
import { useState, useTransition, type FormEvent } from "react";
import { toast } from "sonner";
import { FieldError } from "@/components/ui/FieldError";
import { submitReportAction } from "@/app/actions/reports";
import { toUserMessage } from "@/lib/reportError";
import {
  REPORT_REASONS,
  RIGHTS_REASONS,
  type ReportReason,
} from "@/lib/policies";

type Errors = Partial<Record<"reason" | "details" | "name" | "email" | "goodFaith" | "form", string>>;

const EMAIL_RE = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

export function ReportButton({
  targetKind,
  targetId,
  targetLabel,
}: {
  targetKind: "artist" | "artwork";
  targetId: string;
  /** Shown in the dialog so the reporter knows what they're reporting. */
  targetLabel: string;
}) {
  const { isSignedIn } = useUser();
  const [open, setOpen] = useState(false);
  const [reason, setReason] = useState<ReportReason | "">("");
  const [details, setDetails] = useState("");
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [goodFaith, setGoodFaith] = useState(false);
  const [errors, setErrors] = useState<Errors>({});
  const [isPending, startTransition] = useTransition();

  const needsIdentity = reason !== "" && RIGHTS_REASONS.includes(reason);

  function reset() {
    setReason("");
    setDetails("");
    setGoodFaith(false);
    setErrors({});
  }

  function handleOpenChange(next: boolean) {
    if (!next) reset();
    setOpen(next);
  }

  function validate(): Errors {
    const e: Errors = {};
    if (!reason) e.reason = "Choose what's wrong.";
    if (details.trim().length < 10) e.details = "Tell us a little more (at least 10 characters).";
    if (details.length > 4000) e.details = "Keep it under 4,000 characters.";
    if (needsIdentity) {
      if (!name.trim()) e.name = "We need your name for this kind of report.";
      if (!isSignedIn && !EMAIL_RE.test(email.trim())) {
        e.email = "We need an email address we can reach you at.";
      }
      if (!goodFaith) e.goodFaith = "Please confirm the statement.";
    } else if (!isSignedIn && email.trim() && !EMAIL_RE.test(email.trim())) {
      e.email = "That doesn't look like an email address.";
    }
    return e;
  }

  function onSubmit(ev: FormEvent<HTMLFormElement>) {
    ev.preventDefault();
    if (isPending) return;
    const e = validate();
    setErrors(e);
    if (Object.keys(e).length > 0) return;

    startTransition(async () => {
      try {
        const result = await submitReportAction({
          target_kind: targetKind,
          target_id: targetId,
          reason: reason as ReportReason,
          details: details.trim(),
          reporter_name: name.trim() || undefined,
          reporter_email: isSignedIn ? undefined : email.trim() || undefined,
          good_faith_confirmed: goodFaith,
        });
        if (!result.ok) {
          setErrors({ form: result.message });
          return;
        }
        handleOpenChange(false);
        toast.success("Thanks — we'll review this report.");
      } catch (err) {
        setErrors({
          form: toUserMessage(
            err,
            "Couldn't send your report. Try again, or email info@wander.gallery.",
            { surface: "report-dialog", targetKind },
          ),
        });
      }
    });
  }

  return (
    <Dialog.Root open={open} onOpenChange={handleOpenChange}>
      <Dialog.Trigger asChild>
        <button
          type="button"
          className="text-xs text-muted hover:text-foreground underline underline-offset-2"
        >
          Report
        </button>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 bg-foreground/30 backdrop-blur-sm z-40" />
        <Dialog.Content
          className="fixed left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 z-50 w-[92vw] max-w-md max-h-[90vh] overflow-y-auto bg-surface border border-border p-6 shadow-2xl"
          aria-describedby={undefined}
        >
          <Dialog.Title className="font-serif text-2xl mb-1">Report</Dialog.Title>
          <p className="text-xs text-muted mb-4">
            Reporting <strong className="text-foreground">{targetLabel}</strong>.
            We review every report. See our{" "}
            <Link href="/content-policy" className="underline hover:text-foreground">
              content policy
            </Link>{" "}
            for what we remove and how.
          </p>

          <form onSubmit={onSubmit} className="space-y-4" noValidate>
            <fieldset>
              <legend className="text-sm mb-2">What&apos;s wrong?</legend>
              <div className="space-y-1.5">
                {REPORT_REASONS.map((r) => (
                  <label key={r.value} className="flex items-start gap-2 text-sm">
                    <input
                      type="radio"
                      name="reason"
                      value={r.value}
                      checked={reason === r.value}
                      onChange={() => {
                        setReason(r.value);
                        setErrors((e) => ({ ...e, reason: undefined }));
                      }}
                      className="mt-1"
                    />
                    <span>{r.label}</span>
                  </label>
                ))}
              </div>
              <FieldError message={errors.reason ?? null} />
            </fieldset>

            <label className="block">
              <span className="text-sm">Details</span>
              <textarea
                value={details}
                onChange={(e) => setDetails(e.target.value)}
                rows={4}
                placeholder={
                  reason === "copyright"
                    ? "Which work is yours, and where it was first published (a link helps)."
                    : "What's the problem? Links help."
                }
                className="mt-1 w-full border border-border bg-background px-3 py-2 text-sm"
              />
              <FieldError message={errors.details ?? null} />
            </label>

            {(needsIdentity || !isSignedIn) && (
              <label className="block">
                <span className="text-sm">
                  Your name{needsIdentity ? "" : " (optional)"}
                </span>
                <input
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  className="mt-1 w-full border border-border bg-background px-3 py-2 text-sm"
                />
                <FieldError message={errors.name ?? null} />
              </label>
            )}

            {!isSignedIn && (
              <label className="block">
                <span className="text-sm">
                  Email{needsIdentity ? "" : " (optional — so we can follow up)"}
                </span>
                <input
                  type="email"
                  value={email}
                  onChange={(e) => setEmail(e.target.value)}
                  className="mt-1 w-full border border-border bg-background px-3 py-2 text-sm"
                />
                <FieldError message={errors.email ?? null} />
              </label>
            )}

            {needsIdentity && (
              <label className="flex items-start gap-2 text-sm">
                <input
                  type="checkbox"
                  checked={goodFaith}
                  onChange={(e) => setGoodFaith(e.target.checked)}
                  className="mt-1"
                />
                <span>
                  I believe in good faith that this use isn&apos;t authorised,
                  and the information in this report is accurate. I&apos;m the
                  rights holder or authorised to act for them.
                </span>
              </label>
            )}
            <FieldError message={errors.goodFaith ?? null} />

            {errors.form && (
              <p className="text-sm text-foreground bg-background border border-border p-3">
                {errors.form}
              </p>
            )}

            <div className="flex gap-2 pt-1">
              <button
                type="submit"
                disabled={isPending}
                className="flex-1 py-2 bg-foreground text-background text-sm hover:bg-foreground/90 disabled:opacity-50"
              >
                {isPending ? "Sending…" : "Send report"}
              </button>
              <Dialog.Close asChild>
                <button
                  type="button"
                  className="px-4 py-2 border border-border text-sm hover:bg-background"
                >
                  Cancel
                </button>
              </Dialog.Close>
            </div>
          </form>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
