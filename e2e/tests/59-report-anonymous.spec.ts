import { test, expect } from "@playwright/test";

/**
 * T-093 — anonymous "Report" on an artwork.
 *
 *  1. Open an artwork page, click Report — dialog opens.
 *  2. Submitting empty shows inline errors (JS validation, no HTML).
 *  3. A copyright report asks for name, email and the good-faith box.
 *  4. A "Something else" report with details sends → dialog closes, toast.
 *
 * Writes a real `content_reports` row to the local Postgres (and a
 * `content_report_notify_admins` job, which the local worker sends to
 * the disabled email client).
 */
test("anonymous report: validation, rights fields, submit", async ({ page }) => {
  await page.goto("/search?q=ukiyo");
  await page.locator("a[href^='/artworks/']").first().click();
  await expect(page).toHaveURL(/\/artworks\/[0-9a-f-]{36}/);

  await page.getByRole("button", { name: "Report" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole("link", { name: "content policy" })).toBeVisible();

  // 2. Empty submit → inline errors.
  await dialog.getByRole("button", { name: "Send report" }).click();
  await expect(dialog.getByText("Choose what's wrong.")).toBeVisible();

  // 3. Copyright needs identity + good-faith statement.
  await dialog.getByLabel(/Copyright/).check();
  await expect(dialog.getByText(/I believe in good faith/)).toBeVisible();
  await dialog.getByLabel("Details").fill("This is my photograph, first published on my site.");
  await dialog.getByRole("button", { name: "Send report" }).click();
  await expect(dialog.getByText(/We need your name/)).toBeVisible();

  // 4. Switch to "Something else" — identity becomes optional.
  await dialog.getByLabel("Something else").check();
  await expect(dialog.getByText(/I believe in good faith/)).toHaveCount(0);
  await dialog.getByRole("button", { name: "Send report" }).click();

  await expect(dialog).toBeHidden({ timeout: 10_000 });
  await expect(page.getByText(/we'll review this report/i)).toBeVisible();
});
