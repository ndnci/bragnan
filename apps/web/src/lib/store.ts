"use client";

import type { NextModel } from "./modelChoice";
import { create } from "zustand";
import { panelOfSection } from "./settingsTabs";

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
  | "success"
  /** No model is connected: it cannot answer yet (shown at rest, never in the demo). */
  | "unconfigured";

export type PanelId =
  | "activity"
  | "files"
  | "memory"
  | "vault"
  | "tasks"
  | "calendar"
  | "automations"
  | "stats"
  | "apps"
  | "skills"
  | "health"
  // Two spaces: what is yours, and what applies to everyone on the instance.
  | "account"
  | "admin";

interface UiState {
  presence: PresenceState;
  menuOpen: boolean;
  panel: PanelId | null;
  /** Last opened panel, kept while the modal plays its exit transition (title stays labelled). */
  lastPanel: PanelId | null;
  /** The task open in the Tasks panel (set from a notification too). */
  focusTask: string | null;
  /** The person to show in the Memory panel (from a birthday notification). */
  focusPerson: string | null;
  /** The section to show when My Bragnan or Administration opens. */
  settingsTab: string | null;
  /** The automation open in the Automations panel (set from a notification too). */
  focusAutomation: string | null;
  /** A file to show in the Files panel (from a notification). */
  focusFile: string | null;
  /** What the Files panel shows: Bragnan's files (null) or a connected drive (its id). */
  fileSource: string | null;
  setFileSource: (id: string | null) => void;
  /** Opens Files on a connected drive. */
  openDrive: (id: string) => void;
  /** How My Bragnan → Import opens: an archive upload, or a fetch over SSH (ADR-0057). */
  importMethod: "archive" | "ssh";
  setImportMethod: (method: "archive" | "ssh") => void;
  /** The Vault opens on its payments (back from allowing a card issuer, ADR-0079). */
  vaultPayments: boolean;
  openVaultPayments: () => void;
  setVaultPayments: (open: boolean) => void;
  /** The app open in the Apps panel (`org.example.weather`), from a notification too. */
  focusApp: string | null;
  /** Bumped to open the microphone again (continuous voice conversation, VO-001). */
  listenRequest: number;
  requestListen: () => void;
  setPresence: (s: PresenceState) => void;
  setMenuOpen: (open: boolean) => void;
  openPanel: (id: PanelId) => void;
  closePanel: () => void;
  openTask: (id: string) => void;
  setFocusTask: (id: string | null) => void;
  openPerson: (id: string) => void;
  setFocusPerson: (id: string | null) => void;
  openSettings: (tab: string) => void;
  openAutomation: (id: string) => void;
  setFocusAutomation: (id: string | null) => void;
  openFile: (id: string) => void;
  setFocusFile: (id: string | null) => void;
  openApp: (id: string) => void;
  setFocusApp: (id: string | null) => void;
  /** An app draft (written by the assistant) to open over Apps. */
  focusDraft: string | null;
  openDraft: (id: string) => void;
  setFocusDraft: (id: string | null) => void;
  /** A past request to show on the presence screen (from the search). */
  focusRequest: { id: string; question: string; conversationId: string } | null;
  openRequest: (r: { id: string; question: string; conversationId: string }) => void;
  setFocusRequest: (r: null) => void;
  /** Words to search in Memory when it opens (from the search). */
  memoryQuery: string | null;
  openMemorySearch: (q: string) => void;
  setMemoryQuery: (q: null) => void;
  /** The notification inbox in the header (opened from the sphere's approval badge too). */
  inboxOpen: boolean;
  setInboxOpen: (open: boolean) => void;
  /** The subject open in the inbox (ADR-0068); none: the list of subjects. */
  inboxSubject: string | null;
  setInboxSubject: (id: string | null) => void;
  /** Opens the inbox at a subject (from a link or a push). */
  openInboxSubject: (id: string) => void;
  /** The menu of the avatar. */
  avatarOpen: boolean;
  setAvatarOpen: (open: boolean) => void;
  /** A request prepared elsewhere (Activity's "Make it an app"), put in the composer to read and send. */
  composerDraft: string | null;
  draftRequest: (text: string) => void;
  setComposerDraft: (text: null) => void;
  /** Ideas of automations to fill in, shown above the composer ("New automation", ADR-0066). */
  automationTemplates: boolean;
  openAutomationTemplates: () => void;
  setAutomationTemplates: (open: boolean) => void;
  /** The model chosen for the next message only (ADR-0076); sent with it, then forgotten. */
  nextModel: NextModel | null;
  setNextModel: (model: NextModel | null) => void;
  /** The window that chooses a model, opened from the composer or from a run that failed. */
  modelPicker: boolean;
  setModelPicker: (open: boolean) => void;
  /** The dialog that connects a model, asked for from the sphere or the composer. */
  addProviderOpen: boolean;
  setAddProviderOpen: (open: boolean) => void;
  /**
   * Opens where models are connected, with that dialog: Administration → Shared models for an
   * administrator (for everyone), My Bragnan → Models otherwise.
   */
  connectModel: (admin: boolean) => void;
  /** The setup assistant (first visit, or reopened from My Bragnan → Assistant). */
  onboardingOpen: boolean;
  setOnboardingOpen: (open: boolean) => void;
}

export const useUi = create<UiState>((set) => ({
  presence: "idle",
  menuOpen: false,
  panel: null,
  lastPanel: null,
  focusTask: null,
  focusPerson: null,
  settingsTab: null,
  focusAutomation: null,
  focusFile: null,
  fileSource: null,
  setFileSource: (fileSource) => set({ fileSource }),
  openDrive: (fileSource) =>
    set({ panel: "files", lastPanel: "files", menuOpen: false, focusFile: null, fileSource }),
  importMethod: "archive",
  setImportMethod: (importMethod) => set({ importMethod }),
  focusApp: null,
  focusDraft: null,
  focusRequest: null,
  memoryQuery: null,
  inboxOpen: false,
  inboxSubject: null,
  avatarOpen: false,
  composerDraft: null,
  draftRequest: (composerDraft) => set({ composerDraft, panel: null, menuOpen: false }),
  setComposerDraft: (composerDraft) => set({ composerDraft }),
  automationTemplates: false,
  openAutomationTemplates: () => set({ automationTemplates: true, panel: null, menuOpen: false }),
  setAutomationTemplates: (automationTemplates) => set({ automationTemplates }),
  nextModel: null,
  setNextModel: (nextModel) => set({ nextModel }),
  modelPicker: false,
  setModelPicker: (modelPicker) => set({ modelPicker }),
  onboardingOpen: false,
  addProviderOpen: false,
  vaultPayments: false,
  openVaultPayments: () => set({ panel: "vault", lastPanel: "vault", menuOpen: false, vaultPayments: true }),
  setVaultPayments: (vaultPayments) => set({ vaultPayments }),
  listenRequest: 0,
  requestListen: () => set((s) => ({ listenRequest: s.listenRequest + 1 })),
  setPresence: (presence) => set({ presence }),
  setMenuOpen: (menuOpen) => set({ menuOpen }),
  // Opened from the menu: no focused person or preselected tab.
  openPanel: (panel) =>
    set({
      panel,
      lastPanel: panel,
      menuOpen: false,
      focusPerson: null,
      settingsTab: null,
      focusAutomation: null,
      focusFile: null,
      focusApp: null,
      focusDraft: null,
    }),
  closePanel: () => set({ panel: null }),
  openTask: (focusTask) => set({ panel: "tasks", lastPanel: "tasks", menuOpen: false, focusTask }),
  setFocusTask: (focusTask) => set({ focusTask }),
  openPerson: (focusPerson) => set({ panel: "memory", lastPanel: "memory", menuOpen: false, focusPerson }),
  setFocusPerson: (focusPerson) => set({ focusPerson }),
  // Opens a section wherever it lives (My Bragnan or Administration).
  openSettings: (settingsTab) => {
    const panel = panelOfSection(settingsTab);
    set({ panel, lastPanel: panel, menuOpen: false, settingsTab });
  },
  openAutomation: (focusAutomation) =>
    set({ panel: "automations", lastPanel: "automations", menuOpen: false, focusAutomation }),
  setFocusAutomation: (focusAutomation) => set({ focusAutomation }),
  openFile: (focusFile) => set({ panel: "files", lastPanel: "files", menuOpen: false, focusFile }),
  setFocusFile: (focusFile) => set({ focusFile }),
  openApp: (focusApp) => set({ panel: "apps", lastPanel: "apps", menuOpen: false, focusApp }),
  setFocusApp: (focusApp) => set({ focusApp }),
  openDraft: (focusDraft) =>
    set({
      panel: "apps",
      lastPanel: "apps",
      menuOpen: false,
      focusApp: null,
      focusDraft,
    }),
  setFocusDraft: (focusDraft) => set({ focusDraft }),
  // The presence screen is behind every panel: close them to show the request.
  openRequest: (focusRequest) => set({ panel: null, menuOpen: false, focusRequest }),
  setFocusRequest: (focusRequest) => set({ focusRequest }),
  openMemorySearch: (memoryQuery) =>
    set({ panel: "memory", lastPanel: "memory", menuOpen: false, focusPerson: null, memoryQuery }),
  setMemoryQuery: (memoryQuery) => set({ memoryQuery }),
  // Closing the inbox goes back to the list of subjects: the next opening starts there.
  setInboxOpen: (inboxOpen) => set(inboxOpen ? { inboxOpen } : { inboxOpen, inboxSubject: null }),
  setInboxSubject: (inboxSubject) => set({ inboxSubject }),
  openInboxSubject: (inboxSubject) => set({ inboxSubject, inboxOpen: true, menuOpen: false }),
  setAvatarOpen: (avatarOpen) => set({ avatarOpen }),
  setOnboardingOpen: (onboardingOpen) => set({ onboardingOpen }),
  setAddProviderOpen: (addProviderOpen) => set({ addProviderOpen }),
  connectModel: (admin) => {
    const settingsTab = admin ? "providers" : "models";
    const panel = panelOfSection(settingsTab);
    set({ panel, lastPanel: panel, menuOpen: false, settingsTab, addProviderOpen: true });
  },
}));

/** Opens what a notification is about. Returns whether it knew the subject. */
export function openSubject(
  subject: { kind?: string; id?: string; url?: string } | null | undefined,
): boolean {
  const ui = useUi.getState();
  if (!subject?.kind) return false;
  if (subject.kind === "task" && subject.id) ui.openTask(subject.id);
  else if (subject.kind === "person" && subject.id) ui.openPerson(subject.id);
  else if (subject.kind === "settings" && subject.id) ui.openSettings(subject.id);
  else if (subject.kind === "automation" && subject.id) ui.openAutomation(subject.id);
  else if (subject.kind === "file" && subject.id) ui.openFile(subject.id);
  else if (subject.kind === "app" && subject.id) ui.openApp(subject.id);
  // Submissions to an instance's own registry (ADR-0020) now live in the Apps screen.
  else if (subject.kind === "app_submission") ui.openPanel("apps");
  else if (subject.kind === "app_draft" && subject.id) ui.openDraft(subject.id);
  else if (subject.kind === "inbox_subject" && subject.id) ui.openInboxSubject(subject.id);
  // An issue or a pull request on GitHub (ADR-0078): opened there, in a new tab, never as a script.
  else if (subject.kind === "github" && githubPage(subject.url))
    window.open(subject.url, "_blank", "noopener,noreferrer");
  else return false;
  return true;
}

/** A web page address (https), as GitHub gives for issues and pull requests. */
export function githubPage(url: string | undefined): url is string {
  if (!url) return false;
  try {
    return new URL(url).protocol === "https:";
  } catch {
    return false;
  }
}
