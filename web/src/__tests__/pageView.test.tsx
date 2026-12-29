// @vitest-environment happy-dom

/**
 * T-097 — PageViewTracker sends one `page_viewed` per page after a
 * continuous visible dwell, with secret path tokens redacted.
 */

import { render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

let mockPath = "/artworks/abc";
vi.mock("next/navigation", () => ({ usePathname: () => mockPath }));

import { PAGE_VIEW_DWELL_MS, PageViewTracker, redactPath } from "@/components/PageViewTracker";
import { __resetForTests, flush } from "@/lib/events";

type Sent = { name: string; properties: Record<string, unknown> };

function setVisibility(state: "visible" | "hidden") {
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => state });
  document.dispatchEvent(new Event("visibilitychange"));
}

describe("PageViewTracker", () => {
  let sent: Sent[];

  beforeEach(() => {
    sent = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_url: string, init?: RequestInit) => {
        sent.push(...JSON.parse(init?.body as string).events);
        return new Response(null, { status: 202 });
      }),
    );
    vi.useFakeTimers();
    setVisibility("visible");
    mockPath = "/artworks/abc";
  });

  afterEach(() => {
    __resetForTests();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("sends page_viewed once the page has been visible for the dwell", () => {
    render(<PageViewTracker />);
    vi.advanceTimersByTime(PAGE_VIEW_DWELL_MS - 1);
    flush();
    expect(sent).toEqual([]);

    vi.advanceTimersByTime(1);
    flush();
    expect(sent).toEqual([{ name: "page_viewed", properties: { path: "/artworks/abc" } }]);

    // Only once per page.
    vi.advanceTimersByTime(PAGE_VIEW_DWELL_MS * 3);
    flush();
    expect(sent).toHaveLength(1);
  });

  it("does not count a page that leaves before the dwell", () => {
    const { unmount } = render(<PageViewTracker />);
    vi.advanceTimersByTime(PAGE_VIEW_DWELL_MS / 2);
    unmount();
    vi.advanceTimersByTime(PAGE_VIEW_DWELL_MS);
    flush();
    expect(sent).toEqual([]);
  });

  it("resets the dwell when the tab is hidden", () => {
    render(<PageViewTracker />);
    vi.advanceTimersByTime(PAGE_VIEW_DWELL_MS - 500);
    setVisibility("hidden");
    vi.advanceTimersByTime(PAGE_VIEW_DWELL_MS);
    flush();
    expect(sent).toEqual([]);

    setVisibility("visible");
    vi.advanceTimersByTime(PAGE_VIEW_DWELL_MS);
    flush();
    expect(sent).toHaveLength(1);
  });

  it("redacts secret tokens in the path", () => {
    mockPath = "/preview/0123abcd/artworks/x";
    render(<PageViewTracker />);
    vi.advanceTimersByTime(PAGE_VIEW_DWELL_MS);
    flush();
    expect(sent[0].properties.path).toBe("/preview/:token/artworks/x");
  });
});

describe("redactPath", () => {
  it.each([
    ["/u/abc123", "/u/:token"],
    ["/inquiries/verify/tok", "/inquiries/verify/:token"],
    ["/preview/tok", "/preview/:token"],
    ["/artists/someone", "/artists/someone"],
    ["/", "/"],
  ])("%s → %s", (input, out) => {
    expect(redactPath(input)).toBe(out);
  });
});
