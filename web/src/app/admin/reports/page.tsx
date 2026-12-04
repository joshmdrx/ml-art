import type { Metadata } from "next";
import Link from "next/link";
import { TopNav } from "@/components/TopNav";
import { AdminReportRow } from "@/components/admin/AdminReportRow";
import { listAdminReports, type ReportStatus } from "@/lib/api";

export const metadata: Metadata = {
  title: "Admin · Reports",
  robots: { index: false, follow: false },
};

type Search = { status?: string; cursor?: string };

const TABS: { value: ReportStatus; label: string }[] = [
  { value: "open", label: "Open" },
  { value: "actioned", label: "Actioned" },
  { value: "dismissed", label: "Dismissed" },
];

/**
 * T-093 — content-report queue (the "Report" link on artist pages and
 * artworks). Open reports are oldest-first so they're worked in order;
 * resolved tabs are newest-first.
 *
 * Each row offers the actions the content policy describes: remove the
 * artwork, pause the artist page, suspend the owner's account, then
 * close the report as actioned or dismissed. Every action is audited.
 * Copyright notices should be acted on promptly — that's what keeps
 * Wander's hosting defence.
 */
export default async function AdminReportsPage({
  searchParams,
}: {
  searchParams: Promise<Search>;
}) {
  const sp = await searchParams;
  const status: ReportStatus =
    sp.status === "actioned" || sp.status === "dismissed" ? sp.status : "open";
  const page = await listAdminReports({ status, cursor: sp.cursor }).catch(() => null);
  const items = page?.items ?? [];

  return (
    <>
      <TopNav />
      <main className="flex-1 mx-auto w-full max-w-screen-lg px-6 py-12">
        <header className="mb-6">
          <p className="text-xs text-muted mb-1">
            <Link href="/admin" className="hover:text-foreground">
              ← Admin
            </Link>
          </p>
          <h1 className="font-serif text-3xl tracking-tight">Reports</h1>
          <p className="mt-2 text-sm text-muted">
            What people flagged with the Report link. Act on copyright and
            illegal-content reports quickly; see the{" "}
            <Link href="/content-policy" className="underline">
              content policy
            </Link>{" "}
            for what we promise.
          </p>
        </header>

        <nav className="mb-6 flex gap-4 text-sm">
          {TABS.map((t) => (
            <Link
              key={t.value}
              href={`/admin/reports?status=${t.value}`}
              className={
                t.value === status
                  ? "underline underline-offset-4"
                  : "text-muted hover:text-foreground"
              }
            >
              {t.label}
            </Link>
          ))}
        </nav>

        {page === null ? (
          <p className="text-sm text-muted">Couldn&apos;t load reports. Refresh to try again.</p>
        ) : items.length === 0 ? (
          <p className="text-sm text-muted">
            {status === "open" ? "No open reports." : "Nothing here yet."}
          </p>
        ) : (
          <ul className="border border-border divide-y divide-border bg-surface">
            {items.map((r) => (
              <AdminReportRow key={r.id} report={r} />
            ))}
          </ul>
        )}

        {page?.next_cursor && (
          <div className="mt-6 text-center">
            <Link
              href={`/admin/reports?status=${status}&cursor=${page.next_cursor}`}
              className="text-sm text-muted hover:text-foreground underline underline-offset-2"
            >
              Next page →
            </Link>
          </div>
        )}
      </main>
    </>
  );
}
