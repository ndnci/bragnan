"use client";

import { create } from "zustand";

/** Perceptible states of the presence sphere (spec §5). */
export type PresenceState =
  | "idle"
  | "listening"
  | "transcribing"
  | "thinking"
  | "working"
  | "speaking"
  | "waitingConfirmation"
  | "humanControl"
  | "offline"
  | "error"
  | "success";

export type PanelId =
  | "activity"
  | "files"
  | "memory"
  | "vault"
  | "tasks"
  | "automations"
  | "stats"
  | "apps"
  | "health"
  | "settings";

interface UiState {
  presence: PresenceState;
  menuOpen: boolean;
  panel: PanelId | null;
  /** Last opened panel, kept while the modal plays its exit transition (title stays labelled). */
  lastPanel: PanelId | null;
  guideStep: number | null;
  /** The task open in the Tasks panel (set from a notification too). */
  focusTask: string | null;
  setPresence: (s: PresenceState) => void;
  setMenuOpen: (open: boolean) => void;
  openPanel: (id: PanelId) => void;
  closePanel: () => void;
  setGuideStep: (step: number | null) => void;
  openTask: (id: string) => void;
  setFocusTask: (id: string | null) => void;
}

export const useUi = create<UiState>((set) => ({
  presence: "idle",
  menuOpen: false,
  panel: null,
  lastPanel: null,
  guideStep: null,
  focusTask: null,
  setPresence: (presence) => set({ presence }),
  setMenuOpen: (menuOpen) => set({ menuOpen }),
  openPanel: (panel) => set({ panel, lastPanel: panel, menuOpen: false }),
  closePanel: () => set({ panel: null }),
  setGuideStep: (guideStep) => set({ guideStep }),
  openTask: (focusTask) => set({ panel: "tasks", lastPanel: "tasks", menuOpen: false, focusTask }),
  setFocusTask: (focusTask) => set({ focusTask }),
}));
