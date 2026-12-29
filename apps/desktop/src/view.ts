// What the Rust side tells the app's own page (src-tauri/src/home.rs), and how it is said.

export type Texts = { [key: string]: string | Texts };

export type Look = {
  locale: string;
  texts: Texts;
  version: string;
  here: Here;
  /** The Bragnan of this computer is not among the instances. */
  apart: boolean;
  /** A later version is out. */
  newer: string | null;
  /** `own`: the one of this computer. */
  instances: { id: string; host: string; own: boolean }[];
  /** The browser is open on this one. */
  waiting: { host: string; address: string; page: string } | null;
  /** A link that nobody here asked for. */
  offered: { host: string; fingerprint: string | null } | null;
  /** Just connected: whether it may also work on this computer is asked. */
  fresh: string | null;
  /** The menu of the icon asked for what this one may do here. */
  rights_of: string | null;
  /** A terminal asked to uninstall the app. */
  leaving: boolean;
  /** How the app would leave this computer (`uninstall.how`). */
  leaves: { way: "package" | "file" | "uninstaller" | "trash" | "unknown"; path?: string };
  trouble: string | null;
  /** The address of the instance that closed the session, to connect it again. */
  closed: string | null;
  options: {
    notifications: boolean;
    keep: boolean;
    shortcut: string | null;
    dictation: string | null;
    ask: string | null;
  };
  autostart: boolean;
  /** To talk, to dictate, and to ask about what is selected (ADR-0206). */
  keys: [Keys, Keys, Keys];
  /** This system lets the app type in another program, and read what is selected there. */
  types: boolean;
};

/** What to install with Bragnan on this computer. */
export type Choices = Record<"search" | "programs" | "meaning" | "voice" | "count", boolean>;

/** Bragnan itself on this computer (src-tauri/src/here). */
export type Here = {
  system: "windows" | "mac" | "linux";
  now:
    | { is: "none" | "restart" | "account" | "starting" | "running" | "stopped" }
    | { is: "copying" | "opening" | "removing" }
    | { is: "installing"; part: string; parts: string[] }
    | { is: "failed"; why: string; said: string | null };
  /** Where this app and the browsers of this computer find it. */
  address: string;
  /** The address for the person's other devices. */
  outside: string | null;
  choices: Choices;
  /** Where the last copy is. */
  copy: string | null;
  said: string | null;
  /** What no browser opened: the person opens it. */
  page: string | null;
};

export type Needs = {
  /** Null when this computer does not say it. */
  memory_gb: number | null;
  free_gb: number | null;
  least_free_gb: number;
  good_memory_gb: number;
  little_memory: boolean;
  why_not: string | null;
};

export type Keys = { all: string[]; state: "works" | "system" | "taken" | "missing" | "off" };

/** What the page asks about: an error of one question is not left under the next. */
export const about = ({ offered, waiting }: Pick<Look, "offered" | "waiting">): string =>
  offered ? `offered ${offered.host} ${offered.fingerprint}` : waiting ? `waiting ${waiting.host}` : "";

/** It is being installed, or waits for its first account. */
export const beingMade = (now: Here["now"]): boolean =>
  ["installing", "restart", "failed", "account"].includes(now.is);

/** The text at `path`, its values in their places. */
export function say(texts: Texts, path: string, values: Record<string, string> = {}): string {
  let at: string | Texts | undefined = texts;
  for (const part of path.split(".")) at = typeof at === "object" ? at[part] : undefined;
  if (typeof at !== "string") return path;
  return at.replace(/\{(\w+)\}/g, (whole, name: string) => values[name] ?? whole);
}

/** The keys as they are written on a keyboard. */
export function keysOf(shortcut: string, mac: boolean): string {
  const names: Record<string, string> = mac
    ? { CommandOrControl: "⌘", Shift: "⇧", Alt: "⌥" }
    : { CommandOrControl: "Ctrl" };
  return shortcut
    .split("+")
    .map((key) => names[key] ?? key)
    .join(mac ? " " : " + ");
}

/** What the state of a shortcut asks to be said, or what it is for. */
export function shortcutNote(state: Keys["state"], help = "options.shortcutHelp"): string {
  switch (state) {
    case "system":
      return "options.shortcutSystem";
    case "taken":
      return "options.shortcutTaken";
    case "missing":
      return "options.shortcutMissing";
    default:
      return help;
  }
}
