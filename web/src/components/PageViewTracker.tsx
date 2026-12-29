"use client";

/**
 * T-097 — the real-visitor signal. Sends one `page_viewed` event per
 * page once the page has been visible for `PAGE_VIEW_DWELL_MS`.
 *
 * Why client-side: the server-side `artwork_viewed` / `artist_viewed`
 * events fire on every SSR render, so crawlers and scrapers count the
 * same as people. This one needs JavaScript and a visible tab for a
 * few seconds, which HTML fetchers and most headless scrapers (they
 * load a page and leave) never do. Count `page_viewed` to answer "how
 * many people visited"; see `scripts/visitors.sh`.
 *
 * Only the path is sent — no query string — and secret tokens in the
 * path are redacted before it leaves the browser.
 */

import { usePathname } from "next/navigation";
import { useEffect } from "react";

import { track } from "@/lib/events";

export const PAGE_VIEW_DWELL_MS = 3000;

/** Replace path segments that are secrets (draft-preview tokens,
 *  unsubscribe tokens, inquiry verification tokens) with a placeholder. */
export function redactPath(path: string): string {
  return path
    .replace(/^\/preview\/[^/]+/, "/preview/:token")
    .replace(/^\/u\/[^/]+/, "/u/:token")
    .replace(/^\/inquiries\/verify\/[^/]+/, "/inquiries/verify/:token");
}

export function PageViewTracker() {
  const pathname = usePathname();

  useEffect(() => {
    if (!pathname) return;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let sent = false;

    // The dwell must be continuous: hiding the tab resets it.
    const start = () => {
      if (sent || timer !== null || document.visibilityState !== "visible") return;
      timer = setTimeout(() => {
        timer = null;
        sent = true;
        track("page_viewed", { path: redactPath(pathname) });
      }, PAGE_VIEW_DWELL_MS);
    };
    const stop = () => {
      if (timer !== null) {
        clearTimeout(timer);
        timer = null;
      }
    };
    const onVisibility = () =>
      document.visibilityState === "visible" ? start() : stop();

    start();
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      stop();
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [pathname]);

  return null;
}
