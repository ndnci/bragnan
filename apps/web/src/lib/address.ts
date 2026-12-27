"use client";

// Following the browser when it moves by itself (ADR-0081): back, forward, a reload, a link from
// another page. The address says what is on screen; the app reads it here and writes it through
// the store's `go` (lib/history.ts).

import { asQuote } from "@bragnan/client/draft";
import { usePathname } from "next/navigation";
import { useEffect, useLayoutEffect } from "react";
import { BASE, DEMO, tidy, trailHere } from "./history";
import { oldLink } from "./oldLinks";
import { HOME, routeOf, type Route } from "./routes";
import { useUi } from "./store";

/** What an address of this site shows: today's, one of an old link, or the demo's `?at=`. */
export function routeAt(address: string, base = BASE, demo = DEMO): Route | null {
  const url = new URL(address, "http://local");
  const pathname = url.pathname.startsWith(`${base}/`) ? url.pathname.slice(base.length) : "/";
  const at = demo ? url.searchParams.get("at") : null;
  const old = oldLink(pathname + url.search);
  return routeOf(at ?? old ?? pathname + url.search);
}

/** Reads the address bar into the app. */
function follow() {
  const route = routeAt(window.location.pathname + window.location.search) ?? HOME;
  useUi.getState().arrive(route, trailHere());
  // Once Next.js listens to the history (its own effects run after ours), so that it knows too.
  setTimeout(() => tidy(useUi.getState().route));
}

/** What the person selected in another program (ADR-0206), under what they were writing, for them to ask about it. */
function takeAbout() {
  const holder = window as { bragnanAbout?: unknown };
  const words = holder.bragnanAbout;
  delete holder.bragnanAbout;
  if (typeof words !== "string" || !words.trim()) return;
  const written = document.querySelector<HTMLTextAreaElement>("textarea[data-composer]")?.value.trimEnd();
  useUi.getState().draftRequest([written, asQuote(words)].filter(Boolean).join("\n\n"));
  setTimeout(() => document.querySelector<HTMLElement>("[data-composer]")?.focus());
}

/** Keeps the app and the address bar together. Once, on the presence screen. */
export function useAddress() {
  // Also what Next.js itself navigates to (after signing in, from the import link).
  const pathname = usePathname();
  useLayoutEffect(follow, [pathname]);
  useEffect(() => {
    window.addEventListener("popstate", follow);
    // A notification clicked while the app is open: the service worker hands its link over.
    const onMessage = (e: MessageEvent) => {
      const data = e.data as { type?: string; url?: string } | null;
      if (data?.type !== "bragnan:open" || typeof data.url !== "string") return;
      const route = routeAt(data.url);
      if (route) useUi.getState().go(route);
    };
    // What the desktop app says to its window (ADR-0143): a notification clicked, the shortcut pressed.
    // This page can only tell it about the phrase that wakes Bragnan (desktopApp.ts).
    const onDesktop = (e: Event) => {
      const said = (e as CustomEvent<{ open?: unknown; talk?: unknown; about?: unknown } | null>).detail;
      const route = typeof said?.open === "string" ? routeAt(said.open) : null;
      if (route) useUi.getState().go(route);
      if (said?.about === true) takeAbout();
      if (said?.talk === true) {
        useUi.getState().go(HOME);
        // Once the message box is on the screen again.
        setTimeout(() => document.querySelector<HTMLElement>("[data-composer]")?.focus());
      }
    };
    window.addEventListener("bragnan:desktop", onDesktop);
    // The app may have said it before this page listened.
    takeAbout();
    const workers = "serviceWorker" in navigator ? navigator.serviceWorker : null;
    workers?.addEventListener("message", onMessage);
    return () => {
      window.removeEventListener("popstate", follow);
      window.removeEventListener("bragnan:desktop", onDesktop);
      workers?.removeEventListener("message", onMessage);
    };
  }, []);
}
