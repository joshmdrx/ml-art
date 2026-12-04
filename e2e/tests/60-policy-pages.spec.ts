import { test, expect } from "@playwright/test";

/**
 * T-093 — policy pages render, carry a version date, and cross-link.
 * The home footer links to all three.
 */
for (const [path, heading] of [
  ["/terms", "Terms"],
  ["/seller-terms", "Seller agreement"],
  ["/content-policy", "Content policy"],
] as const) {
  test(`${path} renders with a last-updated date`, async ({ page }) => {
    await page.goto(path);
    await expect(page.getByRole("heading", { level: 1, name: heading })).toBeVisible();
    await expect(page.getByText(/Last updated \d{1,2} \w+ \d{4}/)).toBeVisible();
    await expect(page.getByRole("link", { name: "content policy" }).first()).toBeVisible();
  });
}

test("content policy explains AI labelling and copyright notices", async ({ page }) => {
  await page.goto("/content-policy");
  await expect(page.locator("#ai")).toHaveText(/AI-generated work/);
  await expect(page.getByRole("heading", { name: "Copyright notices" })).toBeVisible();
});

test("home footer links to the policies", async ({ page }) => {
  await page.goto("/");
  const footer = page.locator("footer");
  for (const name of ["Terms", "Seller terms", "Content policy"]) {
    await expect(footer.getByRole("link", { name })).toBeVisible();
  }
});
