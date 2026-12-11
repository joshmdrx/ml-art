import type { Metadata } from "next";
import { redirect } from "next/navigation";
import { auth } from "@clerk/nextjs/server";
import { StudioSettingsForm } from "@/components/StudioSettingsForm";
import { StudioLocationsManager } from "@/components/StudioLocationsManager";
import { CreatorOrderEditor } from "@/components/studio/CreatorOrderEditor";
import { PublishPageBanner } from "@/components/studio/PublishPageBanner";
import { getStudioMe, listStudioCreators, listStudioLocations } from "@/lib/api";
import { operatorDetails } from "@/lib/operator";
import { reportError } from "@/lib/reportError";

export const metadata: Metadata = {
  title: "Studio settings",
};

/**
 * `/studio/settings` — the artist's profile + visibility controls.
 *
 * States:
 *   - signed-out → /sign-in?redirect_url=/studio/settings
 *   - signed-in non-artist → /onboarding (self-serve mint flow,
 *     T-012 Phase 1)
 *   - signed-in artist → form pre-filled with `getStudioMe()` result
 */
export default async function StudioSettingsPage() {
  const { userId } = await auth();
  if (!userId) {
    redirect("/sign-in?redirect_url=" + encodeURIComponent("/studio/settings"));
  }

  let artist;
  try {
    artist = await getStudioMe();
  } catch (e) {
    reportError(e, { surface: "studio-settings" });
    artist = null;
  }
  if (!artist) {
    redirect("/onboarding");
  }

  // Locations: same null-collapses-failure pattern as the rest of the
  // studio surface.
  let locations: Awaited<ReturnType<typeof listStudioLocations>> = null;
  try {
    locations = await listStudioLocations();
  } catch (e) {
    reportError(e, { surface: "studio-locations" });
  }

  // T-096 — galleries order the artists they show.
  let creators: Awaited<ReturnType<typeof listStudioCreators>> = null;
  if (artist.entity_type === "gallery") {
    try {
      creators = await listStudioCreators();
    } catch (e) {
      reportError(e, { surface: "studio-creators" });
    }
  }

  return (
    <div className="max-w-3xl">
      <header className="mb-8">
        <h1 className="font-serif text-3xl tracking-tight">Settings</h1>
        <p className="mt-2 text-sm text-muted">
          Edit your profile, statement, and visibility.
        </p>
      </header>

      {artist.status === "pending" && !artist.editing_draft && (
        <PublishPageBanner
          slug={artist.slug}
          termsAccepted={artist.terms_accepted ?? false}
          operator={operatorDetails()}
        />
      )}
      <StudioSettingsForm initial={artist} />
      <StudioLocationsManager initial={locations ?? []} />
      {creators && creators.length > 1 && (
        <CreatorOrderEditor initial={creators} slug={artist.slug} />
      )}
    </div>
  );
}
