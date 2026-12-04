import Link from "next/link";
import { SignUp } from "@clerk/nextjs";

export default function SignUpPage() {
  return (
    <main className="flex flex-1 flex-col items-center justify-center gap-4 py-16">
      <SignUp />
      {/* T-093 — sign-up notice. Artists also tick the terms box when they
          publish a page (recorded per version in policy_acceptances). */}
      <p className="max-w-sm px-6 text-center text-xs text-muted">
        By creating an account you agree to Wander&apos;s{" "}
        <Link href="/terms" className="underline hover:text-foreground">
          terms
        </Link>
        ,{" "}
        <Link href="/content-policy" className="underline hover:text-foreground">
          content policy
        </Link>{" "}
        and{" "}
        <Link href="/privacy" className="underline hover:text-foreground">
          privacy notice
        </Link>
        .
      </p>
    </main>
  );
}
