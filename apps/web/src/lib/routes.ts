// Every address of the app, in one table: which path shows which screen, in both directions. The
// address bar is the truth about what is on screen (ADR-0081): reloading, sharing a link and the
// browser's back button all come back to the same place. `contracts/app-routes.json` is written
// from this table; the links the server sends (emails, sign-ins) and the documentation are checked
// against it, so none of them can lead nowhere.

import { settingsTabs, type SectionsPanelId } from "./settingsTabs";

export const PANELS = [
  // Every request (ADR-0119), opened from the cards beside the sphere.
  "requests",
  "activity",
  "files",
  "memory",
  "vault",
  "tasks",
  "tables",
  "calendar",
  "automations",
  // The homes people connect (ADR-0309); `/account/home` is the home screen.
  "home",
  "stats",
  "apps",
  "skills",
  "health",
  "spaces",
  // Two spaces: what is yours, and what applies to everyone on the instance.
  "account",
  "admin",
] as const;

export type PanelId = (typeof PANELS)[number];

export type MemoryTab = "memories" | "topics" | "documents" | "knowledge" | "graph" | "people";
/** The topics as a table (or as last chosen), cards or bubbles; looking for a request by its words, or with
 * the assistant. */
export type RequestsPage = "table" | "cards" | "canvas" | "search" | "find";
export type FilesView = "all" | "recent" | "favorites" | "trash" | "sorting";
export type SpaceView = "conversations" | "automations" | "settings";
export type TasksView = "list" | "board" | "calendar" | "goals";
export type CalendarView = "day" | "week" | "month";
export type AppsFilter = "all" | "installed" | "updates";
export type VaultView = "transfer" | "sources" | "payments";

/** The presence screen: the sphere, a request and its answer, or the open inbox. */
export interface HomeRoute {
  panel: null;
  /** The request shown under the sphere. */
  request?: string;
  /** Its details are open: everything the agent did for it. */
  details?: true;
  /** Its answer takes the whole window. */
  answer?: true;
  /** The window of its helpers is open: on all of them (true) or on one (its id). */
  helpers?: true | string;
  /** The answers of several models to its message are side by side. */
  compare?: true;
  /** Two people talk, each in their language (ADR-0201). */
  interpreter?: true;
  /** Bragnan is talked with in real time (ADR-0203). */
  talk?: true;
  /** The inbox is open: on its list (true) or on a subject (its id). */
  inbox?: true | string;
  /** The other side of the home screen (ADR-0260): all the pages of the person (true), or one of them (its id). */
  pages?: true | string;
}

export type PanelRoute =
  | { panel: "requests"; view?: RequestsPage }
  | { panel: "activity"; run?: string }
  /** `edit`: the text of the open file is being changed (ADR-0110). */
  | {
      panel: "files";
      view?: FilesView;
      folder?: string;
      file?: string;
      edit?: true;
      drive?: string;
      trail?: string[];
    }
  /** `id`: the topic, the shared space (knowledge) or the person that is open. */
  | { panel: "memory"; tab?: MemoryTab; id?: string }
  | { panel: "vault"; view?: VaultView; item?: string }
  /** `list`: one of the person's lists (its id), or `inbox` for the tasks in no list. */
  | { panel: "tasks"; view?: TasksView; list?: string; task?: string }
  /** A table, in one of its views; `row`: the row that is open. */
  | { panel: "tables"; table?: string; view?: string; row?: string }
  /** Without a view, the one that fits the screen; without a date, today. */
  | { panel: "calendar"; view?: CalendarView | "calls"; date?: string }
  /** `ask`: the window that asks Bragnan to repair or change it (ADR-0187). */
  | { panel: "automations"; automation?: string; ask?: true }
  /** The shared spaces: one of them, in one of its views, or a conversation of one (its id). `list`: all of them. */
  | { panel: "spaces"; space?: string; view?: SpaceView; thread?: string; list?: true }
  /** One of the homes the person can open. */
  | { panel: "home"; home?: string }
  | { panel: "stats" }
  | { panel: "health" }
  /** `open`: the app's own page, not its card. */
  | { panel: "apps"; filter?: AppsFilter; app?: string; open?: true; draft?: string }
  /** `view`: what Bragnan learned, the packs or the catalog, where `entry` is the one whose page is open. */
  | { panel: "skills"; skill?: string; view?: "learned" | "packs" | "catalog"; entry?: string }
  | SectionRoute;
/**
 * `entry`: what is open in a view of a section (a small model taught a task, ADR-0114). `list`: the space
 * itself. A phone shows its sections there (lib/sections.ts); a wide screen always has one open.
 */
export type SectionRoute = {
  panel: SectionsPanelId;
  section: string;
  view?: string;
  entry?: string;
  list?: true;
};

export type Route = HomeRoute | PanelRoute;
export type RouteOf<P extends PanelId> = Extract<PanelRoute, { panel: P }>;

export const HOME: HomeRoute = { panel: null };

const ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
/** An app id: a reverse domain such as `org.example.weather`. */
const APP_ID = /^[a-z0-9-]+(\.[a-z0-9-]+){1,7}$/;
const DATE = /^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])$/;

/** What each `{name}` of a path accepts; `{trail...}` takes the rest of the path, whatever it is. */
const PARAMS: Record<string, (value: string) => boolean> = {
  id: (v) => ID.test(v),
  helper: (v) => ID.test(v),
  view: (v) => ID.test(v),
  row: (v) => ID.test(v),
  app: (v) => v.length <= 200 && APP_ID.test(v),
  word: (v) => /^[a-z0-9-]{1,64}$/.test(v),
  date: (v) => DATE.test(v) && !Number.isNaN(Date.parse(`${v}T00:00:00Z`)),
};

type Params = {
  id: string;
  helper: string;
  view: string;
  row: string;
  app: string;
  word: string;
  date: string;
  trail: string[];
};
type Entry = { path: string; read: (p: Params, query: URLSearchParams) => Route };

/** A section's name in an address: `githubApp` → `github-app`. */
function slugOf(section: string): string {
  return section.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);
}

/** The section a space opens on. */
export function firstSection(panel: SectionsPanelId): string {
  return settingsTabs.find((t) => t.panel === panel)!.id;
}

/** Views inside a section that have an address of their own. */
const SECTION_VIEWS: Record<string, readonly string[]> = {
  home: ["layouts", "layouts-phone", "layouts-make"],
  import: ["ssh", "conversations"],
  updates: ["versions"],
};

function tasksList(query: URLSearchParams): { list?: string } {
  const list = query.get("list");
  return list && (list === "inbox" || ID.test(list)) ? { list } : {};
}

const ENTRIES: Entry[] = [
  { path: "/", read: () => HOME },
  { path: "/requests/{id}", read: ({ id }) => ({ panel: null, request: id }) },
  { path: "/requests/{id}/details", read: ({ id }) => ({ panel: null, request: id, details: true }) },
  { path: "/requests/{id}/answer", read: ({ id }) => ({ panel: null, request: id, answer: true }) },
  { path: "/requests/{id}/compare", read: ({ id }) => ({ panel: null, request: id, compare: true }) },
  { path: "/requests/{id}/helpers", read: ({ id }) => ({ panel: null, request: id, helpers: true }) },
  {
    path: "/requests/{id}/helpers/{helper}",
    read: ({ id, helper }) => ({ panel: null, request: id, helpers: helper }),
  },
  { path: "/interpreter", read: () => ({ panel: null, interpreter: true }) },
  { path: "/talk", read: () => ({ panel: null, talk: true }) },
  { path: "/pages", read: () => ({ panel: null, pages: true }) },
  { path: "/pages/{id}", read: ({ id }) => ({ panel: null, pages: id }) },
  { path: "/requests", read: () => ({ panel: "requests" }) },
  ...(["table", "cards", "canvas", "search", "find"] as const).map((view): Entry => ({
    path: `/requests/${view}`,
    read: () => ({ panel: "requests", view }),
  })),
  { path: "/inbox", read: () => ({ panel: null, inbox: true }) },
  { path: "/inbox/{id}", read: ({ id }) => ({ panel: null, inbox: id }) },

  { path: "/activity", read: () => ({ panel: "activity" }) },
  { path: "/activity/{id}", read: ({ id }) => ({ panel: "activity", run: id }) },

  { path: "/files", read: () => ({ panel: "files" }) },
  ...(["recent", "favorites", "trash", "sorting"] as const).map((view): Entry => ({
    path: `/files/${view}`,
    read: () => ({ panel: "files", view }),
  })),
  { path: "/files/folders/{id}", read: ({ id }) => ({ panel: "files", folder: id }) },
  { path: "/files/drives/{id}", read: ({ id }) => ({ panel: "files", drive: id }) },
  {
    path: "/files/drives/{id}/{trail...}",
    read: ({ id, trail }) => ({ panel: "files", drive: id, trail }),
  },
  { path: "/files/{id}", read: ({ id }) => ({ panel: "files", file: id }) },
  { path: "/files/{id}/edit", read: ({ id }) => ({ panel: "files", file: id, edit: true }) },

  { path: "/memory", read: () => ({ panel: "memory" }) },
  ...(["topics", "documents", "knowledge", "graph", "people"] as const).map((tab): Entry => ({
    path: `/memory/${tab}`,
    read: () => ({ panel: "memory", tab }),
  })),
  ...(["topics", "knowledge", "people"] as const).map((tab): Entry => ({
    path: `/memory/${tab}/{id}`,
    read: ({ id }) => ({ panel: "memory", tab, id }),
  })),

  { path: "/vault", read: () => ({ panel: "vault" }) },
  ...(["transfer", "sources", "payments"] as const).map((view): Entry => ({
    path: `/vault/${view}`,
    read: () => ({ panel: "vault", view }),
  })),
  { path: "/vault/{id}", read: ({ id }) => ({ panel: "vault", item: id }) },

  { path: "/tasks", read: (_, q) => ({ panel: "tasks", ...tasksList(q) }) },
  ...(["board", "calendar"] as const).map((view): Entry => ({
    path: `/tasks/${view}`,
    read: (_, q) => ({ panel: "tasks", view, ...tasksList(q) }),
  })),
  { path: "/tasks/goals", read: () => ({ panel: "tasks", view: "goals" }) },
  { path: "/tasks/{id}", read: ({ id }) => ({ panel: "tasks", task: id }) },
  { path: "/tables", read: () => ({ panel: "tables" }) },
  { path: "/tables/{id}", read: ({ id }) => ({ panel: "tables", table: id }) },
  { path: "/tables/{id}/views/{view}", read: ({ id, view }) => ({ panel: "tables", table: id, view }) },
  { path: "/tables/{id}/rows/{row}", read: ({ id, row }) => ({ panel: "tables", table: id, row }) },

  { path: "/calendar", read: () => ({ panel: "calendar" }) },
  { path: "/calendar/calls", read: () => ({ panel: "calendar", view: "calls" }) },
  ...(["day", "week", "month"] as const).flatMap((view): Entry[] => [
    { path: `/calendar/${view}`, read: () => ({ panel: "calendar", view }) },
    { path: `/calendar/${view}/{date}`, read: ({ date }) => ({ panel: "calendar", view, date }) },
  ]),

  { path: "/home", read: () => ({ panel: "home" }) },
  { path: "/home/{id}", read: ({ id }) => ({ panel: "home", home: id }) },
  { path: "/automations", read: () => ({ panel: "automations" }) },
  { path: "/automations/{id}", read: ({ id }) => ({ panel: "automations", automation: id }) },
  { path: "/automations/{id}/ask", read: ({ id }) => ({ panel: "automations", automation: id, ask: true }) },
  { path: "/spaces", read: () => ({ panel: "spaces" }) },
  { path: "/spaces/all", read: () => ({ panel: "spaces", list: true }) },
  { path: "/spaces/conversations/{id}", read: ({ id }) => ({ panel: "spaces", thread: id }) },
  { path: "/spaces/{id}", read: ({ id }) => ({ panel: "spaces", space: id }) },
  {
    path: "/spaces/{id}/automations",
    read: ({ id }) => ({ panel: "spaces", space: id, view: "automations" }),
  },
  { path: "/spaces/{id}/settings", read: ({ id }) => ({ panel: "spaces", space: id, view: "settings" }) },
  { path: "/stats", read: () => ({ panel: "stats" }) },

  { path: "/apps", read: () => ({ panel: "apps" }) },
  ...(["installed", "updates"] as const).map((filter): Entry => ({
    path: `/apps/${filter}`,
    read: () => ({ panel: "apps", filter }),
  })),
  { path: "/apps/drafts/{id}", read: ({ id }) => ({ panel: "apps", draft: id }) },
  { path: "/apps/{app}", read: ({ app }) => ({ panel: "apps", app }) },
  { path: "/apps/{app}/open", read: ({ app }) => ({ panel: "apps", app, open: true }) },

  { path: "/skills", read: () => ({ panel: "skills" }) },
  { path: "/skills/learned", read: () => ({ panel: "skills", view: "learned" }) },
  { path: "/skills/packs", read: () => ({ panel: "skills", view: "packs" }) },
  { path: "/skills/packs/{word}", read: ({ word }) => ({ panel: "skills", view: "packs", entry: word }) },
  { path: "/skills/catalog", read: () => ({ panel: "skills", view: "catalog" }) },
  { path: "/skills/catalog/{app}", read: ({ app }) => ({ panel: "skills", view: "catalog", entry: app }) },
  { path: "/skills/{id}", read: ({ id }) => ({ panel: "skills", skill: id }) },
  { path: "/health", read: () => ({ panel: "health" }) },

  ...(["account", "admin"] as const).map((panel): Entry => ({
    path: `/${panel}`,
    read: () => ({ panel, section: firstSection(panel), list: true }),
  })),
  {
    path: "/account/training/taught/{id}",
    read: ({ id }) => ({ panel: "account", section: "training", view: "taught", entry: id }),
  },
  {
    path: "/account/training/robots/{id}",
    read: ({ id }) => ({ panel: "account", section: "training", view: "robots", entry: id }),
  },
  {
    path: "/account/training/{id}",
    read: ({ id }) => ({ panel: "account", section: "training", view: id }),
  },
  {
    path: "/account/computers/{id}",
    read: ({ id }) => ({ panel: "account", section: "computers", entry: id }),
  },
  {
    path: "/account/import/conversations/{id}",
    read: ({ id }) => ({ panel: "account", section: "import", view: "conversations", entry: id }),
  },
  ...settingsTabs.flatMap(({ id, panel }): Entry[] => [
    { path: `/${panel}/${slugOf(id)}`, read: () => ({ panel, section: id }) },
    ...(SECTION_VIEWS[id] ?? []).map((view): Entry => ({
      path: `/${panel}/${slugOf(id)}/${view}`,
      read: () => ({ panel, section: id, view }),
    })),
  ]),
];

/** The pages outside the presence screen: signing in, a new instance, an invitation, importing, a desktop app, an
 *  answer somebody shared, an app or a page somebody put on the web. */
export const PAGES = [
  "/login",
  "/setup",
  "/invite",
  "/import",
  "/connect",
  "/shared",
  "/p/{address}",
  "/page/{address}",
] as const;

/** Addresses a view had before it moved to another section: they go on opening it. */
const MOVED: Entry[] = SECTION_VIEWS.home!.map((view) => ({
  path: `/account/general/${view}`,
  read: () => ({ panel: "account", section: "home", view }),
}));

/** Every path of the app, as `contracts/app-routes.json` lists them. */
export const PATHS: readonly string[] = ENTRIES.map((e) => e.path);

/**
 * A folder of a connected drive in an address. Some drives name folders by their whole path:
 * `/` becomes `~`, because servers on the way may read an encoded slash as a separator.
 */
function encodePart(id: string): string {
  return encodeURIComponent(id).replace(/~/g, "%7E").replace(/%2F/gi, "~");
}

function decodePart(part: string): string | null {
  try {
    return decodeURIComponent(part.replace(/~/g, "%2F"));
  } catch {
    return null;
  }
}

function match(pattern: string, parts: readonly string[]): Params | null {
  const wanted = pattern.split("/").filter(Boolean);
  const params: Params = { id: "", helper: "", view: "", row: "", app: "", word: "", date: "", trail: [] };
  for (const [i, want] of wanted.entries()) {
    if (want === "{trail...}") {
      const rest = parts.slice(i).map(decodePart);
      if (rest.length === 0 || rest.some((p) => !p)) return null;
      params.trail = rest as string[];
      return params;
    }
    const part = parts[i];
    if (part === undefined) return null;
    const name = /^\{(id|helper|view|row|app|word|date)\}$/.exec(want)?.[1] as
      Exclude<keyof Params, "trail"> | undefined;
    if (!name) {
      if (part !== want) return null;
    } else {
      if (!PARAMS[name]!(part)) return null;
      params[name] = part;
    }
  }
  return parts.length === wanted.length ? params : null;
}

/** What a path (with its query) shows, or null when the app has no such address. */
export function routeOf(address: string): Route | null {
  // A path of this app only: never another site's address.
  if (!address.startsWith("/") || address.startsWith("//") || address.includes("\\")) return null;
  let url: URL;
  try {
    url = new URL(address, "http://local");
  } catch {
    return null;
  }
  const parts = url.pathname.split("/").filter(Boolean);
  for (const entry of [...ENTRIES, ...MOVED]) {
    const params = match(entry.path, parts);
    if (params) return entry.read(params, url.searchParams);
  }
  return null;
}

function join(...parts: (string | false | undefined)[]): string {
  return `/${parts.filter(Boolean).join("/")}`;
}

/** The address of what a route shows: one address per place. */
export function pathOf(route: Route): string {
  switch (route.panel) {
    case null:
      if (route.inbox) return join("inbox", route.inbox === true ? undefined : route.inbox);
      if (route.interpreter) return "/interpreter";
      if (route.talk) return "/talk";
      if (route.pages) return join("pages", route.pages === true ? undefined : route.pages);
      if (!route.request) return "/";
      if (route.helpers)
        return join("requests", route.request, "helpers", route.helpers !== true && route.helpers);
      if (route.compare) return join("requests", route.request, "compare");
      return join("requests", route.request, route.details ? "details" : route.answer && "answer");
    case "requests":
      return join("requests", route.view);
    case "activity":
      return join("activity", route.run);
    case "files":
      if (route.file) return join("files", route.file, route.edit && "edit");
      if (route.drive) return join("files", "drives", route.drive, ...(route.trail ?? []).map(encodePart));
      if (route.folder) return join("files", "folders", route.folder);
      return join("files", route.view === "all" ? undefined : route.view);
    case "memory":
      return route.tab && route.tab !== "memories" ? join("memory", route.tab, route.id) : "/memory";
    case "vault":
      return join("vault", route.item ?? route.view);
    case "tasks": {
      if (route.task) return join("tasks", route.task);
      const path = join("tasks", route.view === "list" ? undefined : route.view);
      return route.list ? `${path}?list=${route.list}` : path;
    }
    case "spaces":
      if (route.thread) return join("spaces", "conversations", route.thread);
      if (!route.space) return route.list ? "/spaces/all" : "/spaces";
      return join("spaces", route.space, route.view !== "conversations" && route.view);
    case "tables":
      if (!route.table) return "/tables";
      if (route.row) return join("tables", route.table, "rows", route.row);
      return join("tables", route.table, route.view && "views", route.view);
    case "calendar":
      return route.view ? join("calendar", route.view, route.date) : "/calendar";
    case "home":
      return join("home", route.home);
    case "automations":
      return join("automations", route.automation, route.automation && route.ask && "ask");
    case "apps":
      if (route.draft) return join("apps", "drafts", route.draft);
      if (route.app) return join("apps", route.app, route.open && "open");
      return join("apps", route.filter === "all" ? undefined : route.filter);
    case "skills":
      return route.view ? join("skills", route.view, route.entry) : join("skills", route.skill);
    case "account":
    case "admin":
      if (route.list) return join(route.panel);
      return join(route.panel, slugOf(route.section), route.view, route.entry);
    default:
      return join(route.panel);
  }
}

/** What a place of the menus opens on. */
export function routeOfPanel(panel: PanelId): PanelRoute {
  return panel === "account" || panel === "admin"
    ? { panel, section: firstSection(panel), list: true }
    : ({ panel } as PanelRoute);
}

/** What the desktop app asks when it opens the browser: the hash of its secret, and its computer (ADR-0143). */
export type Connecting = { challenge: string; name: string };

/** Reads the address the desktop app opened, or null when it is not one of its own. */
export function connectingOf(address: string): Connecting | null {
  const [path, query = ""] = address.split("#")[0]!.split("?");
  if (path !== "/connect") return null;
  const asked = new URLSearchParams(query);
  const challenge = asked.get("challenge") ?? "";
  // A SHA-256 in base64url, without padding.
  if (!/^[\w-]{43}$/.test(challenge)) return null;
  const name = (asked.get("name") ?? "").replace(/\p{C}/gu, "").trim();
  return { challenge, name: [...name].slice(0, 80).join("") };
}

/**
 * Where to go after signing in: the address that was asked for, when it is one of the app's. What
 * comes back is written from the route, so a made-up `next` cannot send anybody elsewhere.
 */
export function afterSignIn(next: string | null | undefined): string {
  const connecting = next ? connectingOf(next) : null;
  if (connecting) return `/connect?${new URLSearchParams(connecting)}`;
  const route = next ? routeOf(next) : null;
  return route ? pathOf(route) : "/";
}

/** The sign-in page, remembering the address that was asked for. */
export function signInPath(asked: string | null | undefined): string {
  const next = afterSignIn(asked);
  return next === "/" ? "/login" : `/login?next=${encodeURIComponent(next)}`;
}
