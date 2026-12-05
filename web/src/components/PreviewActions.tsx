"use client";

/**
 * T-086 — Claim / Remove buttons on `/preview/[token]`.
 *
 * Admins (checking a link before sending it) never see Claim; the API
 * refuses them too.
 * Claim: signed-out visitors go to sign-in (or sign-up) and come back
 * here; signed-in visitors claim via a server action, then land in the
 * studio. Expected refusals (account already has a page, link no
 * longer live) render inline rather than as a toast so they persist.
 * T-093: claiming takes ownership of the page, so the visitor ticks the
 * terms checkbox first; the version shown is recorded by the API.
 * Remove: destructive `useConfirm`, then the page re-renders as the
 * "link no longer works" state.
 */

import { useState, useTransition } from "react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { toast } from "sonner";
import { useConfirm } from "@/components/ui/ConfirmDialog";
import { claimPreviewAction, removePreviewAction } from "@/app/actions/preview";
import { AgreementParty } from "@/components/AgreementParty";
import { FieldError } from "@/components/ui/FieldError";
import { TERMS_VERSION } from "@/lib/policies";
import { toUserMessage } from "@/lib/reportError";

const REFUSALS = {
  has_profile:
    "The account you're signed in with already has a page on Wander, and each account can have one. Sign out and claim this with a different account (your gallery's own email works well), or reply to our email and we'll set it up for you.",
  admin: "Admin accounts can't claim pages. Use “Assign to account” on the drafts list instead.",
  gone: "This link no longer works. It may have expired or been replaced.",
  terms_required: "Please read and accept the terms to claim the page.",
  terms_changed: "Our terms changed while this page was open. Reload the page, review them and try again.",
} as const;

export function PreviewActions({
  token,
  name,
  signedIn,
  isAdmin,
  operator,
}: {
  token: string;
  name: string;
  signedIn: boolean;
  /** Admins check links before sending; never offer them Claim. */
  isAdmin: boolean;
  /** Operator name + address for the agreement line (server-only env). */
  operator: string | null;
}) {
  const router = useRouter();
  const confirm = useConfirm();
  const [isPending, startTransition] = useTransition();
  const [problem, setProblem] = useState<string | null>(null);
  const [acceptedTerms, setAcceptedTerms] = useState(false);
  const [termsError, setTermsError] = useState<string | null>(null);
  const returnTo = encodeURIComponent(`/preview/${token}`);

  function claim() {
    setProblem(null);
    if (!acceptedTerms) {
      setTermsError("Please read and accept the terms to claim the page.");
      return;
    }
    setTermsError(null);
    startTransition(async () => {
      try {
        const result = await claimPreviewAction(token, TERMS_VERSION);
        if (result.ok) {
          toast.success(`${name} is yours. It stays unpublished until you publish it.`);
          router.push("/studio");
          return;
        }
        if (result.reason === "signed_out") {
          router.push(`/sign-in?redirect_url=${returnTo}`);
          return;
        }
        setProblem(REFUSALS[result.reason]);
      } catch (e) {
        setProblem(
          toUserMessage(e, "Couldn't claim the page. Try again in a moment.", {
            surface: "draft-preview",
            action: "claim",
          }),
        );
      }
    });
  }

  async function remove() {
    const ok = await confirm({
      title: "Remove this draft?",
      description:
        "The example page is deleted and this link stops working. Nothing about it was ever public.",
      confirmLabel: "Remove it",
      destructive: true,
    });
    if (!ok) return;
    startTransition(async () => {
      try {
        await removePreviewAction(token);
        toast.success("Removed. Thanks for taking a look.");
        router.refresh();
      } catch (e) {
        setProblem(
          toUserMessage(e, "Couldn't remove the draft. Try again in a moment.", {
            surface: "draft-preview",
            action: "remove",
          }),
        );
      }
    });
  }

  return (
    <div className="mt-5">
      {signedIn && !isAdmin && (
        <div className="mb-3">
          <label className="flex items-start gap-2 text-sm">
            <input
              type="checkbox"
              checked={acceptedTerms}
              onChange={(e) => setAcceptedTerms(e.target.checked)}
              className="mt-1"
            />
            <span>
              I agree to Wander&apos;s{" "}
              <Link href="/terms" target="_blank" className="underline">
                terms of use
              </Link>{" "}
              and{" "}
              <Link href="/content-policy" target="_blank" className="underline">
                content policy
              </Link>
              , and I&apos;m authorised to manage this page for {name}.
            </span>
          </label>
          <AgreementParty operator={operator} />
          <FieldError message={termsError} />
        </div>
      )}
      <div className="flex items-center gap-3 flex-wrap">
        {isAdmin ? (
          <p className="text-sm text-muted">
            You&apos;re viewing as an admin, so Claim is hidden. The
            organisation will see a Claim button here.
          </p>
        ) : signedIn ? (
          <button
            type="button"
            disabled={isPending}
            onClick={claim}
            className="px-4 py-2 text-sm border border-foreground bg-foreground text-background disabled:opacity-40"
          >
            Claim this page
          </button>
        ) : (
          <>
            <Link
              href={`/sign-up?redirect_url=${returnTo}`}
              className="px-4 py-2 text-sm border border-foreground bg-foreground text-background"
            >
              Create an account to claim it
            </Link>
            <Link
              href={`/sign-in?redirect_url=${returnTo}`}
              className="text-sm underline hover:no-underline"
            >
              I already have an account
            </Link>
          </>
        )}
        <button
          type="button"
          disabled={isPending}
          onClick={remove}
          className="px-4 py-2 text-sm border border-border bg-background hover:bg-surface disabled:opacity-40"
        >
          Remove it
        </button>
      </div>
      {problem && (
        <p role="alert" className="mt-3 p-3 border border-border bg-background text-sm">
          {problem}
        </p>
      )}
    </div>
  );
}
