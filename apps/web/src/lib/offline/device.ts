"use client";

/**
 * What this device keeps to open without a connection (ADR-0245): whether it does, its copies, and what the
 * screens are told of it.
 */
import { create } from "zustand";
import { Copies } from "./copies";
import { dropShell } from "./shell";
import { Device } from "./store";

const CHOICE = "bragnan-offline";

/** Opened from the home screen or the applications: a device of one's own, most of the time. */
function isInstalled(): boolean {
  if ((navigator as { standalone?: boolean }).standalone) return true;
  return window.matchMedia?.("(display-mode: standalone)").matches ?? false;
}

function chosen(): boolean | null {
  try {
    const said = localStorage.getItem(CHOICE);
    return said === null ? null : said === "on";
  } catch {
    // A browser that keeps nothing keeps no copy either.
    return false;
  }
}

/** Whether this browser can open the app by itself. */
export const canKeep = () =>
  process.env.NEXT_PUBLIC_BRAGNAN_DEMO !== "1" &&
  typeof window !== "undefined" &&
  window.isSecureContext &&
  "serviceWorker" in navigator &&
  "indexedDB" in window &&
  "caches" in window;

/** On by itself in the installed app, off in a tab: a tab may be that of a computer others use. */
export const keeps = () => canKeep() && (chosen() ?? isInstalled());

interface Offline {
  /** What is on screen was read from this device, at this moment (milliseconds); `null`: from the server. */
  since: number | null;
  /** Counts the changes of the choice: whoever shows it reads it again. */
  changes: number;
}

export const useOffline = create<Offline>(() => ({ since: null, changes: 0 }));

/** Several answers come together: the oldest of them says since when it dates, until the server answers again. */
function tell(at: number | null) {
  const { since } = useOffline.getState();
  if (at === null ? since !== null : since === null || at < since) useOffline.setState({ since: at });
}

export const copies = new Copies(new Device(), (request) => globalThis.fetch(request), keeps, tell);

/** Whether the screens show what was kept, for want of an answer. */
export const isCut = () =>
  typeof navigator !== "undefined" && (!navigator.onLine || useOffline.getState().since !== null);

/** Nothing of the person stays on this device; what they chose for it does. */
export async function forgetHere() {
  useOffline.setState({ since: null });
  if (!canKeep()) return;
  await Promise.all([copies.forget(), dropShell()]);
}

export async function setKeeps(on: boolean) {
  try {
    localStorage.setItem(CHOICE, on ? "on" : "off");
  } catch {
    return;
  }
  if (!on) await forgetHere();
  useOffline.setState((s) => ({ changes: s.changes + 1 }));
}
