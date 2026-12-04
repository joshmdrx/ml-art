"use server";

/**
 * T-093 — "Report this" server action. Anyone can report (signed in or
 * not); `lib/api` forwards the Clerk Bearer when there is one so the API
 * can use the account email.
 */

import { createReport, type CreateReportBody } from "@/lib/api";

export async function submitReportAction(
  body: CreateReportBody,
): Promise<{ ok: true } | { ok: false; message: string }> {
  return createReport(body);
}
