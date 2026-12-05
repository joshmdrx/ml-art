"use client";

/**
 * Kicks off (or resumes) Stripe Connect onboarding (M-01/M-06). Calls the
 * `startPayoutOnboarding` server action for a fresh hosted-onboarding URL
 * and redirects the browser to it. The label adapts to onboarding state.
 *
 * T-093 — before the first trip to Stripe the artist ticks the seller
 * agreement checkbox; the version is recorded by the API. Once the
 * current version is on file the checkbox is hidden.
 */

import Link from "next/link";
import { useState, useTransition } from "react";
import { toast } from "sonner";
import { AgreementParty } from "@/components/AgreementParty";
import { FieldError } from "@/components/ui/FieldError";
import { SELLER_TERMS_VERSION } from "@/lib/policies";
import { toUserMessage } from "@/lib/reportError";
import { startPayoutOnboarding } from "@/app/actions/studio";

export function EnableSalesButton({
  started,
  live,
  sellerTermsAccepted,
  operator,
}: {
  started: boolean;
  live: boolean;
  /** T-093 — from `PayoutStatus.seller_terms_accepted`. */
  sellerTermsAccepted: boolean;
  /** Operator name + address for the agreement line (server-only env). */
  operator: string | null;
}) {
  const [isPending, startTransition] = useTransition();
  const [accepted, setAccepted] = useState(false);
  const [termsError, setTermsError] = useState<string | null>(null);
  // Includes sellers who started (or finished) Stripe onboarding before
  // T-093: the API asks them for the agreement on their next visit.
  const needsAcceptance = !sellerTermsAccepted;

  const label = live
    ? "Manage on Stripe"
    : started
      ? "Continue setup"
      : "Set up payouts";

  function onClick() {
    if (isPending) return;
    if (needsAcceptance && !accepted) {
      setTermsError("Please read and accept the seller agreement first.");
      return;
    }
    setTermsError(null);
    startTransition(async () => {
      try {
        const { url } = await startPayoutOnboarding(
          needsAcceptance ? SELLER_TERMS_VERSION : undefined,
        );
        window.location.href = url;
      } catch (err) {
        toast.error(
          toUserMessage(err, "Couldn't open Stripe onboarding. Try again.", {
            surface: "enable-sales",
          })
        );
      }
    });
  }

  return (
    <>
    {needsAcceptance && (
      <div className="mt-4">
        <label className="flex items-start gap-2 text-sm">
          <input
            type="checkbox"
            checked={accepted}
            onChange={(e) => setAccepted(e.target.checked)}
            className="mt-1"
          />
          <span>
            I&apos;ve read and agree to the{" "}
            <Link href="/seller-terms" target="_blank" className="underline">
              seller agreement
            </Link>
            , including Wander&apos;s 15% commission and my responsibilities for
            describing, packing and shipping work I sell.
          </span>
        </label>
        <AgreementParty operator={operator} />
        <FieldError message={termsError} />
      </div>
    )}
    <button
      type="button"
      onClick={onClick}
      disabled={isPending}
      className="mt-4 inline-block px-4 py-2 bg-foreground text-background text-sm hover:bg-foreground/90 transition-colors disabled:opacity-40"
    >
      {isPending ? "Opening Stripe…" : label}
    </button>
    </>
  );
}
