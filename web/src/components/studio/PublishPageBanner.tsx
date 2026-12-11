"use client";

/**
 * T-096 — "Publish your page" for a page that has never been public: a
 * claimed draft (T-086) or a sign-up that stopped before the last
 * onboarding step. Shown at the top of `/studio` and in place of the
 * visibility toggle on `/studio/settings`.
 *
 * Publishing means accepting the terms; the checkbox only appears if the
 * person hasn't accepted the current version (claiming a page already
 * records it). A claimed draft's works go live with the page.
 */

import { useState, useTransition } from "react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { toast } from "sonner";
import { publishMyPage } from "@/app/actions/studio";
import { AgreementParty } from "@/components/AgreementParty";
import { FieldError } from "@/components/ui/FieldError";
import { TERMS_VERSION } from "@/lib/policies";
import { toUserMessage } from "@/lib/reportError";

interface Props {
  slug: string;
  termsAccepted: boolean;
  operator: string | null;
}

export function PublishPageBanner({ slug, termsAccepted, operator }: Props) {
  const router = useRouter();
  const [accepted, setAccepted] = useState(false);
  const [termsError, setTermsError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [isPending, startTransition] = useTransition();

  function onPublish() {
    setError(null);
    if (!termsAccepted && !accepted) {
      setTermsError("Please read and accept the terms to publish.");
      return;
    }
    setTermsError(null);
    startTransition(async () => {
      try {
        await publishMyPage(termsAccepted ? undefined : TERMS_VERSION);
        toast.success("Your page is live.");
        router.refresh();
      } catch (e) {
        setError(
          toUserMessage(e, "Couldn't publish your page. Try again.", {
            surface: "studio-publish",
          }),
        );
      }
    });
  }

  return (
    <section
      aria-labelledby="publish-heading"
      className="mb-8 border border-foreground p-5"
    >
      <h2 id="publish-heading" className="font-serif text-xl">
        Your page isn&apos;t public yet
      </h2>
      <p className="mt-2 text-sm text-muted leading-relaxed">
        Only you can see it. Publishing puts{" "}
        <Link href={`/artists/${slug}`} className="underline">
          your page
        </Link>{" "}
        and its works on Wander, in search and on the map. You can unpublish
        it again from Settings at any time.
      </p>
      {!termsAccepted && (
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
              <Link href="/terms" target="_blank" className="underline">
                terms of use
              </Link>{" "}
              and{" "}
              <Link href="/content-policy" target="_blank" className="underline">
                content policy
              </Link>
              . I made the work I&apos;m publishing, or have the right to publish it,
              and I&apos;ve labelled anything made with AI.
            </span>
          </label>
          <AgreementParty operator={operator} />
          <FieldError message={termsError} />
        </div>
      )}
      <button
        type="button"
        onClick={onPublish}
        disabled={isPending}
        className="mt-4 px-5 py-2 text-sm bg-foreground text-background disabled:opacity-50"
      >
        {isPending ? "Publishing…" : "Publish your page"}
      </button>
      <FieldError message={error} />
    </section>
  );
}
