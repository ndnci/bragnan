"use client";

/**
 * What this device keeps to open without a connection (ADR-0245): whether it does, its copies, and what the
 * screens are told of it.
 */
import { create } from "zustand";
import { dropVoices } from "../keptVoice";
import { Copies } from "./copies";
import { dropShell } from "./shell";
import { Device } from "./store";

const CHOICE = "bragnan-offline";
/** When the lists and the latest answers were last read ahead. */
export const FETCHED = "bragnan-offline-at";
/** This instance lets no device keep anything, as it last said. */
const REFUSED = "bragnan-offline-refused";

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

export function refused(): boolean {
  try {
    return localStorage.getItem(REFUSED) !== null;
  } catch {
    return true;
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
export const keeps = () => canKeep() && !refused() && (chosen() ?? isInstalled());

interface Offline {
  /** What is on screen was read from this device, at this moment (milliseconds); `null`: from the server. */
  since: number | null;
  /** Something on screen is not on this device. */
  missing: boolean;
  /** Counts the changes of the choice: whoever shows it reads it again. */
  changes: number;
}

export const useOffline = create<Offline>(() => ({ since: null, missing: false, changes: 0 }));

/** Several answers come together: the oldest of them says since when it dates, until the server answers again. */
function tell(at: number | "missing" | null) {
  const { since, missing } = useOffline.getState();
  if (at === "missing" || at === null) {
    if (missing !== (at !== null)) useOffline.setState({ missing: at !== null });
    if (at !== null) return;
  }
  if (at === null ? since !== null : since === null || at < since) useOffline.setState({ since: at });
}

export const copies = new Copies(new Device(), (request) => globalThis.fetch(request), keeps, tell);

/** Whether the screens show what was kept, for want of an answer. */
export const isCut = () =>
  typeof navigator !== "undefined" && (!navigator.onLine || useOffline.getState().since !== null);

/** Nothing of the person stays on this device; what they chose for it does. */
export async function forgetHere() {
  useOffline.setState({ since: null, missing: false });
  await dropVoices();
  if (!canKeep()) return;
  localStorage.removeItem(FETCHED);
  await Promise.all([copies.forget(), dropShell()]);
}

/** What the instance says (`offline_copies`): once off, this device forgets what it had, whatever was chosen on it. */
export async function setOffered(offered: boolean) {
  if (offered !== refused()) return;
  try {
    if (offered) localStorage.removeItem(REFUSED);
    else localStorage.setItem(REFUSED, "1");
  } catch {
    return;
  }
  if (!offered) await forgetHere();
  useOffline.setState((s) => ({ changes: s.changes + 1 }));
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
