"use client";

/**
 * T-097 — the real-visitor signal. Sends one `page_viewed` event per
 * page once the page has been visible for `PAGE_VIEW_DWELL_MS` *and*
 * the visitor has scrolled, clicked, tapped or pressed a key.
 *
 * Why client-side: the server-side `artwork_viewed` / `artist_viewed`
 * events fire on every SSR render, so crawlers and scrapers count the
 * same as people. This one needs JavaScript and a visible tab for a
 * few seconds, which HTML fetchers never do. The interaction gate was
 * added after the first day: headless browsers that load the homepage,
 * wait and leave were passing the dwell alone. Count `page_viewed` to
 * answer "how many people visited"; see `scripts/visitors.sh`.
 *
 * The interaction is remembered for the rest of the page load, so after
 * a click to another page the next page counts on dwell alone.
 * Only user-driven input counts (wheel, touch, pointer, key), not
 * `scroll`, which also fires when the router restores scroll position.
 *
 * Only the path is sent — no query string — and secret tokens in the
 * path are redacted before it leaves the browser.
 */

import { usePathname } from "next/navigation";
import { useEffect } from "react";

import { track } from "@/lib/events";

export const PAGE_VIEW_DWELL_MS = 3000;

const INTERACTION_EVENTS = ["wheel", "touchstart", "pointerdown", "keydown"] as const;

let interacted = false;
const onInteract: Array<() => void> = [];

function markInteracted() {
  if (interacted) return;
  interacted = true;
  for (const fn of onInteract.splice(0)) fn();
}

if (typeof window !== "undefined") {
  for (const name of INTERACTION_EVENTS) {
    window.addEventListener(name, markInteracted, { capture: true, passive: true });
  }
}

/** Test hook: forget any interaction seen so far. */
export function __resetInteractionForTests() {
  interacted = false;
  onInteract.length = 0;
}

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
    let dwelled = false;
    let sent = false;
    let active = true;

    const maybeSend = () => {
      if (!active || sent || !dwelled) return;
      if (!interacted) {
        onInteract.push(maybeSend);
        return;
      }
      sent = true;
      track("page_viewed", { path: redactPath(pathname) });
    };

    // The dwell must be continuous: hiding the tab resets it.
    const start = () => {
      if (dwelled || timer !== null || document.visibilityState !== "visible") return;
      timer = setTimeout(() => {
        timer = null;
        dwelled = true;
        maybeSend();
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
      active = false;
      stop();
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [pathname]);

  return null;
}
