"use client";

import type { PresenceState } from "@bragnan/presence/states";
import type { NextModel } from "@bragnan/client/modelChoice";
import type { RequestCard } from "@bragnan/client/cards";
import type { SentFile } from "@bragnan/client/draft";
import type { RequestOptions } from "@bragnan/client/requestLimits";
import { create } from "zustand";
import type { Private } from "./requestLimits";
import { leave, written, type Trail } from "./history";
import {
  firstSection,
  HOME,
  PANELS,
  pathOf,
  routeOfPanel,
  type HomeRoute,
  type PanelId,
  type PanelRoute,
  type Route,
  type RouteOf,
} from "./routes";
import { forgetOne } from "./runsOver";
import { panelOfSection, settingsTabs } from "./settingsTabs";

/** Perceptible states of the presence sphere (spec §5). */
export type { PresenceState } from "@bragnan/presence/states";

export type { PanelId } from "./routes";

/** A request shown on the presence screen, as far as it is known before asking the API. */
export interface ShownRequest {
  id: string;
  question: string;
  conversationId: string;
  files?: string[];
  /** Sent from here just now: its answer may be read aloud. */
  fresh?: boolean;
  /** Its conversation is private (ADR-0118): what follows is too. */
  private?: Private | null;
  /** What is done in its conversation was accepted beforehand when it was sent (ADR-0283). */
  acceptAll?: boolean;
  /** The request whose message it asks again in other words (ADR-0199): it comes in its place. */
  edits?: string;
  /** The conversation of a shared space it was written in (ADR-0271). */
  thread?: string | null;
}

/** A message being changed (ADR-0199), as it was sent: the composer takes it up. */
export interface Editing {
  /** Its request. */
  id: string;
  text: string;
  files: SentFile[];
  options: RequestOptions;
}

interface UiState {
  presence: PresenceState;
  menuOpen: boolean;
  /** What the address bar says is on screen. Changed through `go` alone, which writes both. */
  route: Route;
  /** Where the presence screen was left: closing a panel goes back there. */
  home: HomeRoute;
  /** The home screen as it was before the pages took its place: the button that leaves them goes back there. */
  sphere: HomeRoute;
  /** Shows the pages, or the home screen again. */
  turn: () => void;
  /** Last opened panel, kept while the window plays its exit transition. */
  shown: PanelRoute | null;
  /** The screen this one was opened from, when it was another one. */
  trail: Trail | null;
  /** The open panel (`route.panel`). */
  panel: PanelId | null;
  /** Shows a place and writes its address; `replace` when going back should not return here. */
  go: (route: Route, how?: { replace?: boolean }) => void;
  /** Takes what the address bar says, after the browser moved by itself. */
  arrive: (route: Route, trail: Trail | null) => void;
  /** Goes back to the screen this one was opened from. */
  goBack: () => void;
  /** Opens Files on a connected drive. */
  openDrive: (id: string) => void;
  openVaultPayments: () => void;
  /** Bumped to open the microphone again (continuous voice conversation, VO-001). */
  listenRequest: number;
  /** It was asked where there is no message box: the next one that comes listens at once. */
  listenOnceThere: boolean;
  /** It was asked by the phrase that wakes Bragnan: what is said is sent, and its answer read aloud. */
  byPhrase: boolean;
  requestListen: (how?: { byPhrase: boolean }) => void;
  /** The answer of the next request is read aloud, whatever the settings say. */
  readNext: boolean;
  setReadNext: (readNext: boolean) => void;
  setPresence: (s: PresenceState) => void;
  setMenuOpen: (open: boolean) => void;
  openPanel: (id: PanelId) => void;
  closePanel: () => void;
  openTask: (id: string) => void;
  openPerson: (id: string) => void;
  openSettings: (tab: string) => void;
  openAutomation: (id: string) => void;
  openFile: (id: string) => void;
  openApp: (id: string) => void;
  openDraft: (id: string) => void;
  /** What is known of the request on the presence screen (`home.request`). */
  request: ShownRequest | null;
  /** `full`: its answer takes the whole window. */
  openRequest: (r: ShownRequest, full?: boolean) => void;
  /** Shows the request of a card; the next messages go on with its topic. */
  openCard: (card: Pick<RequestCard, "run_id" | "question" | "conversation_id" | "context_id">) => void;
  /** Requests deleted here: what was read before still names them. */
  deleted: ReadonlySet<string>;
  forgetRequest: (id: string) => void;
  /** The topic of the card that was opened, until the person leaves it. */
  heldTopic: string | null;
  holdTopic: (topic: string | null) => void;
  /** Opens the details of the request on screen, or closes them; `request`: of one that is shown on a page. */
  showDetails: (open: boolean, request?: string) => void;
  /** Opens the window of a request's helpers, on one of them when it is given (ADR-0123). */
  openHelpers: (request: string, helper?: string) => void;
  closeHelpers: () => void;
  /** Opens the answers of several models to the message of a request (ADR-0200). */
  openCompare: (request: string) => void;
  closeCompare: () => void;
  /** Two people talk, each in their language (ADR-0201). Closed, the request that was on screen is back. */
  setInterpreterOpen: (open: boolean) => void;
  /** Bragnan is talked with in real time (ADR-0203). Closed, the request that was on screen is back. */
  setTalkOpen: (open: boolean) => void;
  /** Gives the whole window to the answer on screen, or puts it back in the page; `request` as above. */
  showAnswer: (full: boolean, request?: string) => void;
  /** The request on screen that waits for the person's answer: what they write instead settles it (ADR-0241). */
  awaits: string | null;
  setAwaits: (request: string | null) => void;
  /** Words to search in Memory when it opens (from the search). */
  memoryQuery: string | null;
  openMemorySearch: (q: string) => void;
  setMemoryQuery: (q: null) => void;
  /** Opens the notification inbox in the header, or closes it (`home.inbox`). */
  setInboxOpen: (open: boolean) => void;
  /** Opens the inbox at a subject (ADR-0068), or goes back to the list of subjects. */
  openInboxSubject: (id: string | null) => void;
  /** The menu of the avatar. */
  avatarOpen: boolean;
  setAvatarOpen: (open: boolean) => void;
  /** A request prepared elsewhere (Activity's "Make it an app"), put in the composer to read and send. */
  composerDraft: string | null;
  /** The files that go with it, such as the pictures of a demonstration (ADR-0215). */
  composerFiles: File[];
  /** A server that gives tools, which a pack names: its form opens with it (ADR-0211). */
  serverDraft: { name: string; url: string } | null;
  connectServer: (server: { name: string; url: string }) => void;
  dropServer: () => void;
  draftRequest: (text: string, files?: File[]) => void;
  setComposerDraft: (text: null) => void;
  /** The message that is being changed in the composer; another request on screen ends it. */
  editing: Editing | null;
  setEditing: (editing: Editing | null) => void;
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

/** What a route puts on screen. */
function onScreen(route: Route, trail: Trail | null) {
  return route.panel === null
    ? // The inbox, the interpreter and a talk lie over the presence screen: what is under them stays, and is back
      // once they are closed.
      {
        route,
        trail,
        panel: null,
        menuOpen: false,
        ...(route.inbox || route.interpreter || route.talk
          ? {}
          : { home: route, ...(route.pages ? {} : { sphere: route }) }),
      }
    : { route, trail, panel: route.panel, shown: route, menuOpen: false };
}

/** A message is changed under its conversation: elsewhere, it is left as it was. */
const leftBehind = (from: HomeRoute, to: ReturnType<typeof onScreen>) =>
  "home" in to && to.home && to.home.request !== from.request ? { editing: null } : {};

/** What nobody signed in yet sees: nothing of the person before. */
export const CLOSED = {
  route: HOME,
  home: HOME,
  sphere: HOME,
  shown: null,
  trail: null,
  panel: null,
  request: null,
  heldTopic: null,
  editing: null,
};

/** What is to be written is written on the home screen: the pages have no message box. */
function toComposer({ home, sphere, go, closePanel }: UiState) {
  if (home.pages) go(sphere);
  else closePanel();
}

export const useUi = create<UiState>((set, get) => ({
  presence: "idle",
  awaits: null,
  menuOpen: false,
  ...CLOSED,
  go: (route, how) => {
    const { route: from, trail, home } = get();
    const shown = onScreen(route, written(from, route, trail, how?.replace ?? false));
    set({ ...shown, ...leftBehind(home, shown) });
  },
  arrive: (route, trail) => {
    // The menu stays open when the place did not change.
    if (pathOf(route) === pathOf(get().route)) set({ trail });
    else {
      const shown = onScreen(route, trail);
      set({ ...shown, ...leftBehind(get().home, shown) });
    }
  },
  turn: () => {
    const { home, sphere, go } = get();
    go(home.pages ? sphere : { panel: null, pages: true });
  },
  goBack: () => {
    const { trail } = get();
    if (trail) leave(trail);
  },
  openDrive: (drive) => get().go({ panel: "files", drive }),
  openVaultPayments: () => get().go({ panel: "vault", view: "payments" }),
  memoryQuery: null,
  avatarOpen: false,
  composerDraft: null,
  composerFiles: [],
  serverDraft: null,
  connectServer: (serverDraft) => {
    set({ serverDraft });
    get().openSettings("mcp");
  },
  dropServer: () => set({ serverDraft: null }),
  draftRequest: (composerDraft, composerFiles = []) => {
    toComposer(get());
    set({ composerDraft, composerFiles, editing: null, menuOpen: false });
  },
  setComposerDraft: (composerDraft) => set({ composerDraft, composerFiles: [] }),
  setEditing: (editing) => set({ editing }),
  automationTemplates: false,
  openAutomationTemplates: () => {
    toComposer(get());
    set({ automationTemplates: true, editing: null, menuOpen: false });
  },
  setAutomationTemplates: (automationTemplates) => set({ automationTemplates }),
  nextModel: null,
  setNextModel: (nextModel) => set({ nextModel }),
  modelPicker: false,
  setModelPicker: (modelPicker) => set({ modelPicker }),
  onboardingOpen: false,
  addProviderOpen: false,
  listenRequest: 0,
  byPhrase: false,
  listenOnceThere: false,
  requestListen: (how) => {
    // The pages have no message box: the one that comes with the home screen listens as soon as it is there.
    const away = !!get().home.pages;
    if (away) get().go(get().sphere);
    set((s) => ({
      listenRequest: s.listenRequest + 1,
      listenOnceThere: away,
      byPhrase: how?.byPhrase ?? false,
    }));
  },
  readNext: false,
  setReadNext: (readNext) => set({ readNext }),
  setPresence: (presence) => set({ presence }),
  setAwaits: (awaits) => set({ awaits }),
  setMenuOpen: (menuOpen) => set({ menuOpen }),
  openPanel: (panel) => get().go(routeOfPanel(panel)),
  closePanel: () => {
    if (get().panel) get().go(get().home);
  },
  openTask: (task) => get().go({ panel: "tasks", task }),
  openPerson: (id) => get().go({ panel: "memory", tab: "people", id }),
  // Opens a section wherever it lives (My Bragnan or Administration).
  openSettings: (section) => {
    const panel = panelOfSection(section);
    const known = settingsTabs.some((t) => t.id === section);
    get().go({ panel, section: known ? section : firstSection(panel) });
  },
  openAutomation: (automation) => get().go({ panel: "automations", automation }),
  openFile: (file) => get().go({ panel: "files", file }),
  openApp: (app) => get().go({ panel: "apps", app }),
  openDraft: (draft) => get().go({ panel: "apps", draft }),
  // The presence screen is behind every panel: they close to show the request.
  openRequest: (request, full) => {
    set({ request });
    get().go({ panel: null, request: request.id, ...(full && { answer: true }) });
  },
  openCard: (card) => {
    set({ heldTopic: card.context_id ?? null });
    get().openRequest({ id: card.run_id, question: card.question, conversationId: card.conversation_id });
  },
  deleted: new Set(),
  forgetRequest: (id) => {
    forgetOne(id);
    set((s) => ({ deleted: new Set(s.deleted).add(id) }));
  },
  holdTopic: (heldTopic) => set({ heldTopic }),
  showDetails: (open, shown) => {
    const { home, go } = get();
    const request = home.request ?? (open ? shown : undefined);
    if (request) go({ panel: null, request, ...(open && { details: true }) });
  },
  openHelpers: (request, helper) => get().go({ panel: null, request, helpers: helper ?? true }),
  closeHelpers: () => {
    const { home, go } = get();
    if (home.request) go({ panel: null, request: home.request });
  },
  openCompare: (request) => get().go({ panel: null, request, compare: true }),
  closeCompare: () => {
    const { home, go } = get();
    if (home.request) go({ panel: null, request: home.request });
  },
  setInterpreterOpen: (open) => {
    const { route, home, go } = get();
    const isOpen = route.panel === null && !!route.interpreter;
    if (open !== isOpen) go(open ? { panel: null, interpreter: true } : home);
  },
  setTalkOpen: (open) => {
    const { route, home, go } = get();
    const isOpen = route.panel === null && !!route.talk;
    if (open !== isOpen) go(open ? { panel: null, talk: true } : home);
  },
  showAnswer: (full, shown) => {
    const { home, go } = get();
    const request = home.request ?? (full ? shown : undefined);
    if (request) go({ panel: null, request, ...(full && { answer: true }) });
  },
  openMemorySearch: (memoryQuery) => {
    set({ memoryQuery });
    // Said, for a phone: without it, the screen opens on the list of its pages.
    get().go({ panel: "memory", tab: "memories" });
  },
  setMemoryQuery: (memoryQuery) => set({ memoryQuery }),
  setInboxOpen: (open) => {
    const { route, home, go } = get();
    const isOpen = route.panel === null && !!route.inbox;
    if (open !== isOpen) go(open ? { panel: null, inbox: true } : home);
  },
  openInboxSubject: (id) => get().go({ panel: null, inbox: id ?? true }),
  setAvatarOpen: (avatarOpen) => set({ avatarOpen }),
  setOnboardingOpen: (onboardingOpen) => set({ onboardingOpen }),
  setAddProviderOpen: (addProviderOpen) => set({ addProviderOpen }),
  connectModel: (admin) => {
    get().openSettings(admin ? "providers" : "models");
    set({ addProviderOpen: true });
  },
}));

const REST = Object.fromEntries(PANELS.map((panel) => [panel, routeOfPanel(panel)])) as unknown as Record<
  PanelId,
  PanelRoute
>;

/** What a panel shows: its part of the address, kept while its window closes. */
export function usePanelRoute<P extends PanelId>(panel: P): RouteOf<P> {
  return useUi((s) => (s.shown?.panel === panel ? s.shown : REST[panel])) as RouteOf<P>;
}

/** The inbox: closed (false), open on its list (true), or on a subject (its id). */
export function useInboxRoute(): boolean | string {
  return useUi((s) => (s.route.panel === null && s.route.inbox) || false);
}

/** Opens what a notification is about. Returns whether it knew the subject. */
export function openSubject(
  subject: { kind?: string; id?: string; url?: string } | null | undefined,
): boolean {
  const ui = useUi.getState();
  if (!subject?.kind) return false;
  if (subject.kind === "task" && subject.id) ui.openTask(subject.id);
  else if (subject.kind === "table" && subject.id) ui.go({ panel: "tables", table: subject.id });
  else if (subject.kind === "page" && subject.id) ui.go({ panel: null, pages: subject.id });
  else if (subject.kind === "home" && subject.id) ui.go({ panel: "home", home: subject.id });
  else if (subject.kind === "thread" && subject.id) ui.go({ panel: "spaces", thread: subject.id });
  else if (subject.kind === "goal") ui.go({ panel: "tasks", view: "goals" });
  else if (subject.kind === "call") ui.go({ panel: "calendar", view: "calls" });
  else if (subject.kind === "person" && subject.id) ui.openPerson(subject.id);
  else if (subject.kind === "settings" && subject.id) ui.openSettings(subject.id);
  else if (subject.kind === "automation" && subject.id) ui.openAutomation(subject.id);
  else if (subject.kind === "file" && subject.id) ui.openFile(subject.id);
  else if (subject.kind === "app" && subject.id) ui.openApp(subject.id);
  else if (subject.kind === "skill" && subject.id) ui.go({ panel: "skills", skill: subject.id });
  else if (subject.kind === "pack") ui.go({ panel: "skills", view: "packs", entry: subject.id });
  else if (subject.kind === "catalog_skill" && subject.id)
    ui.go({ panel: "skills", view: "catalog", entry: subject.id });
  // A request, as its address opens it: one that waits at a limit, for instance (ADR-0098).
  else if (subject.kind === "run" && subject.id) ui.go({ panel: null, request: subject.id });
  else if (subject.kind === "health") ui.openPanel("health");
  else if (subject.kind === "memory") ui.openPanel("memory");
  else if (subject.kind === "api") ui.openSettings("apis");
  else if (subject.kind === "mcp") ui.openSettings("mcp");
  else if (subject.kind === "workshop") ui.openSettings("workshop");
  else if (subject.kind === "training" && subject.id)
    ui.go({ panel: "account", section: "training", view: subject.id });
  else if (subject.kind === "teaching" && subject.id)
    ui.go({ panel: "account", section: "training", view: "taught", entry: subject.id });
  else if (subject.kind === "robot" && subject.id)
    ui.go({ panel: "account", section: "training", view: "robots", entry: subject.id });
  // Submissions to an instance's own registry (ADR-0020) now live in the Apps screen.
  else if (subject.kind === "app_submission") ui.openPanel("apps");
  else if (subject.kind === "app_draft" && subject.id) ui.openDraft(subject.id);
  else if (subject.kind === "inbox_subject" && subject.id) ui.openInboxSubject(subject.id);
  // What someone asked for waits at the top of the inbox (ADR-0140).
  else if (subject.kind === "proposal") ui.setInboxOpen(true);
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
