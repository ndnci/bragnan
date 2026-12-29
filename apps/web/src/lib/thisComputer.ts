import { useSyncExternalStore } from "react";
import { useSessions } from "./api";

/**
 * Which of the person's computers this page is on. In the window of the desktop app the server says it: the
 * session is that app's. In a browser, it is the app this very browser connected (ADR-0143, `/connect`),
 * which only this browser remembers: nothing about it is sent.
 */
const KEY = "bragnan.this-computer";
const listeners = new Set<() => void>();

export function rememberThisComputer(session: string) {
  try {
    localStorage.setItem(KEY, session);
  } catch {
    // A browser that keeps nothing: the page does not know its computer, and says nothing of it.
  }
  for (const tell of listeners) tell();
}

const recall = () => {
  try {
    return localStorage.getItem(KEY);
  } catch {
    return null;
  }
};
const listen = (tell: () => void) => {
  listeners.add(tell);
  return () => void listeners.delete(tell);
};

type Session = { id: string; kind: string; current: boolean };

/** The app of this computer among `sessions`, while it is connected. */
export const appHere = <S extends Session>(sessions: readonly S[], remembered: string | null) =>
  sessions.find((s) => s.kind === "desktop" && s.current) ??
  sessions.find((s) => s.kind === "desktop" && s.id === remembered);

export function useThisComputer() {
  const remembered = useSyncExternalStore(listen, recall, () => null);
  const sessions = useSessions();
  return appHere(sessions.data ?? [], remembered);
}
