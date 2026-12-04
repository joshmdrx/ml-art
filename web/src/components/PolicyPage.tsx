import Link from "next/link";
import type { ReactNode } from "react";
import { TopNav } from "@/components/TopNav";
import { policyDate } from "@/lib/policies";

/**
 * T-093 — shared shell for `/terms`, `/seller-terms`, `/content-policy`
 * (and the look `/privacy` already has): serif title, a one-line plain
 * summary, the version date, then the article. Server component.
 */
export function PolicyPage({
  title,
  summary,
  version,
  children,
}: {
  title: string;
  summary: string;
  /** Version string from `lib/policies.ts`; shown as "Last updated". */
  version: string;
  children: ReactNode;
}) {
  return (
    <>
      <TopNav />
      <main className="flex-1 mx-auto w-full max-w-3xl px-6 py-12 md:py-16">
        <header className="mb-10">
          <h1 className="font-serif text-4xl md:text-5xl tracking-tight">{title}</h1>
          <p className="mt-3 text-sm text-muted">{summary}</p>
          <p className="mt-1 text-xs text-muted">Last updated {policyDate(version)}</p>
        </header>
        <article className="space-y-6 text-[15px] leading-relaxed [&_h2]:font-serif [&_h2]:text-2xl [&_h2]:pt-4 [&_ul]:list-disc [&_ul]:pl-5 [&_ul]:space-y-1 [&_a]:underline">
          {children}
          <p className="pt-6 text-sm text-muted">
            See also <Link href="/terms">terms</Link> ·{" "}
            <Link href="/seller-terms">seller agreement</Link> ·{" "}
            <Link href="/content-policy">content policy</Link> ·{" "}
            <Link href="/privacy">privacy</Link>. Questions:{" "}
            <a href="mailto:info@wander.gallery">info@wander.gallery</a>.
          </p>
        </article>
      </main>
    </>
  );
}

/** "Who we are" block. UK e-commerce rules require these details. */
export function BusinessDetails({
  legalName,
  address,
  companyNumber,
  vatNumber,
  email,
}: {
  legalName: string;
  address: string;
  companyNumber?: string;
  vatNumber?: string;
  email: string;
}) {
  return (
    <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-1 text-sm border border-border bg-surface p-4">
      <dt className="text-muted">Operated by</dt>
      <dd>{legalName}</dd>
      <dt className="text-muted">Address</dt>
      <dd>{address}</dd>
      {companyNumber && (
        <>
          <dt className="text-muted">Company no.</dt>
          <dd>{companyNumber}</dd>
        </>
      )}
      {vatNumber && (
        <>
          <dt className="text-muted">VAT no.</dt>
          <dd>{vatNumber}</dd>
        </>
      )}
      <dt className="text-muted">Email</dt>
      <dd>
        <a href={`mailto:${email}`}>{email}</a>
      </dd>
    </dl>
  );
}
