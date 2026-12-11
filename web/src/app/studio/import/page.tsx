import type { Metadata } from "next";
import { redirect } from "next/navigation";
import { auth } from "@clerk/nextjs/server";
import { ShopImportPanel } from "@/components/studio/ShopImportPanel";
import { getStudioMe, getStudioShop } from "@/lib/api";
import { reportError } from "@/lib/reportError";

export const metadata: Metadata = {
  title: "Import from your shop",
};

/**
 * `/studio/import` — bring works in from the page's online shop (T-095).
 *
 * Paste a shop address (Big Cartel, Shopify, WooCommerce, or a website
 * that links to one), check what we found, and import. The import runs
 * in the background; the panel polls for progress. Optionally keeps
 * prices and sold status in step daily.
 */
export default async function StudioImportPage() {
  const { userId } = await auth();
  if (!userId) {
    redirect("/sign-in?redirect_url=" + encodeURIComponent("/studio/import"));
  }

  let artist;
  try {
    artist = await getStudioMe();
  } catch (e) {
    reportError(e, { surface: "studio-import" });
    artist = null;
  }
  if (!artist) {
    redirect("/onboarding");
  }

  let status: Awaited<ReturnType<typeof getStudioShop>> = null;
  try {
    status = await getStudioShop({ cache: "no-store" });
  } catch (e) {
    reportError(e, { surface: "studio-import", call: "shop" });
  }

  const isGallery = artist.entity_type === "gallery";

  return (
    <div className="max-w-3xl">
      <header className="mb-8">
        <h1 className="font-serif text-3xl tracking-tight">Import from your shop</h1>
        <p className="mt-2 text-sm text-muted">
          Already sell online? Bring your works in from your shop instead of adding them one by
          one. We read the shop&apos;s public listings: titles, prices, pictures, sizes
          {isGallery ? ", and the artist behind each work" : ""}.
        </p>
      </header>

      <ShopImportPanel initial={status} isGallery={isGallery} />
    </div>
  );
}
