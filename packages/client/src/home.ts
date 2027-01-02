// The devices of a home on a page, for the web and the phone (ADR-0306). The server reads them in the Home Assistant that the
// person connected (`crates/agent/src/home.rs`).

import type { Schemas } from "@bragnan/sdk";

export type HomeDevice = Schemas["HomeDevice"];
export type HomeDeviceKind = Schemas["HomeDeviceKind"];
export type HomeAction = Schemas["HomeAction"];
export type Home = Schemas["Home"];
/** A home somebody made, with its systems and what the caller may do there (ADR-0309). */
export type ConnectedHome = Schemas["ConnectedHome"];
export type HomeHub = Schemas["HomeHub"];
export type HomeRole = Schemas["HomeRole"];
export type HomeDevices = Schemas["HomeDevices"];
export type HomeArrangement = Schemas["HomeArrangement"];

export type HomeShares = Schemas["HomeShares"];

/** The systems a home is made of, as the ready-made APIs call them (`System` of `crates/agent/src/home/systems.rs`). */
export const HOME_SYSTEMS = ["homeassistant", "openhab", "jeedom", "homey", "hubitat"] as const;
export type HomeSystem = (typeof HOME_SYSTEMS)[number];

/** Their names, which find the widget of a home too: people look for what they have. */
export const HOME_SYSTEM_NAMES = "Home Assistant openHAB Jeedom Homey Hubitat";
/** Whether what a person connected is a system of a home. */
export const isHomeSystem = (service: string | null | undefined): boolean =>
  (HOME_SYSTEMS as readonly (string | null | undefined)[]).includes(service);

/** What somebody who is let in can be given, the least first. */
export const HOME_ROLES = ["see", "command", "manage"] as const;
export type GivenRole = (typeof HOME_ROLES)[number];

const RANK: readonly HomeRole[] = ["see", "command", "manage", "own"];
/** Whether somebody may do there what `least` does. */
export const mayIn = (home: Pick<ConnectedHome, "role">, least: HomeRole): boolean =>
  RANK.indexOf(home.role) >= RANK.indexOf(least);

/** Devices of one widget at most (`MAX_DEVICES` of `crates/pages/src/kinds.rs`). */
export const MOST_DEVICES = 30;

/** The systems tell Bragnan nothing by themselves: they are asked again while a page shows them, sooner while something moves. */
const READ_MS = 15_000;
const MOVING_MS = 2_000;
/** When it did not answer. */
const LATER_MS = 2 * 60_000;

/** What a state is called, in `pages.devices.states` of the catalogs. */
export const HOME_WORDS = [
  "on",
  "off",
  "open",
  "closed",
  "opening",
  "closing",
  "locked",
  "unlocked",
  "locking",
  "unlocking",
  "jammed",
  "detected",
  "clear",
  "low",
  "normal",
  "connected",
  "disconnected",
  "wet",
  "dry",
  "home",
  "away",
  "playing",
  "paused",
  "idle",
  "buffering",
  "heat",
  "cool",
  "heat_cool",
  "auto",
  "drying",
  "fan_only",
  "running",
  "unavailable",
  "unknown",
] as const;
export type HomeWord = (typeof HOME_WORDS)[number];

/** What a sensor with two states means by them: the first is `on`. */
const TWO_STATES: Record<string, readonly [HomeWord, HomeWord]> = {
  door: ["open", "closed"],
  window: ["open", "closed"],
  garage_door: ["open", "closed"],
  opening: ["open", "closed"],
  lock: ["unlocked", "locked"],
  battery: ["low", "normal"],
  connectivity: ["connected", "disconnected"],
  moisture: ["wet", "dry"],
  presence: ["home", "away"],
  motion: ["detected", "clear"],
  moving: ["detected", "clear"],
  occupancy: ["detected", "clear"],
  smoke: ["detected", "clear"],
  gas: ["detected", "clear"],
  carbon_monoxide: ["detected", "clear"],
  problem: ["detected", "clear"],
  safety: ["detected", "clear"],
  sound: ["detected", "clear"],
  tamper: ["detected", "clear"],
  vibration: ["detected", "clear"],
};

const isWord = (word: string): word is HomeWord => (HOME_WORDS as readonly string[]).includes(word);

/** The word for its state; `null` when there is none to say: a figure, the name of a place, a scene. */
export function wordOf(device: Pick<HomeDevice, "kind" | "state" | "class">): HomeWord | null {
  const { kind, state } = device;
  if (state === "unavailable") return "unavailable";
  // The state of a scene or of a button is when it was last pressed, or nothing yet.
  if (kind === "scene" || kind === "button") return null;
  if (state === "unknown") return "unknown";
  if (kind === "sensor") return null;
  if (kind === "script") return state === "on" ? "running" : null;
  if (kind === "person") return state === "home" ? "home" : state === "not_home" ? "away" : null;
  if (kind === "climate" && state === "dry") return "drying";
  if (kind === "binary_sensor" && (state === "on" || state === "off")) {
    const pair = TWO_STATES[device.class ?? ""];
    return pair ? pair[state === "on" ? 0 : 1] : state;
  }
  return isWord(state) ? state : null;
}

/** It is lit, open, running: drawn in colour. */
export function isActive({ kind, state }: Pick<HomeDevice, "kind" | "state">): boolean {
  switch (kind) {
    case "sensor":
    case "scene":
    case "button":
      return false;
    case "person":
      return state === "home";
    case "lock":
      return !["locked", "unavailable", "unknown"].includes(state);
    case "media_player":
      return state === "playing" || state === "buffering" || state === "on";
    default:
      // A heating that says its temperatures only has an empty state.
      return !["", "off", "closed", "unavailable", "unknown"].includes(state);
  }
}

/** What pressing the device itself does; `null` when it has buttons of its own, or only says something. */
export function pressOf(device: HomeDevice): HomeAction | null {
  const has = (action: HomeAction) => (device.can.includes(action) ? action : null);
  switch (device.kind) {
    case "light":
    case "switch":
    case "fan":
    case "humidifier":
      return has(isActive(device) ? "off" : "on");
    case "lock":
      return has(device.state === "locked" ? "unlock" : "lock");
    case "media_player":
      return device.state === "playing"
        ? has("pause")
        : (has("play") ?? has(isActive(device) ? "off" : "on"));
    case "scene":
    case "script":
    case "button":
      return has("run");
    default:
      return null;
  }
}

/** What lets somebody in: it is asked before it is done. */
export function letsIn(
  device: Pick<HomeDevice, "kind" | "class">,
  action: HomeAction,
): "unlock" | "open" | null {
  if (action === "unlock") return "unlock";
  const opens = device.kind === "cover" && ["garage", "door", "gate"].includes(device.class ?? "");
  return opens && (action === "open" || action === "level") ? "open" : null;
}

/** As it will be once the press is done, until it is read again: nobody waits for a light to see its switch move. */
export function pressed(device: HomeDevice, action: HomeAction, value?: number): HomeDevice {
  switch (action) {
    case "on":
      // The mode that a heating comes back to is not known here.
      return device.kind === "climate" ? device : { ...device, state: "on" };
    case "off":
      return { ...device, state: "off" };
    case "level":
      if (device.kind === "light" || device.kind === "fan")
        return { ...device, level: value, state: value ? "on" : "off" };
      return { ...device, level: value };
    case "temperature":
      return { ...device, target: value };
    case "open":
      return { ...device, state: "opening" };
    case "close":
      return { ...device, state: "closing" };
    case "lock":
      return { ...device, state: "locking" };
    case "unlock":
      return { ...device, state: "unlocking" };
    case "play":
      return { ...device, state: "playing" };
    case "pause":
      return { ...device, state: "paused" };
    default:
      return device;
  }
}

/** What was asked, put in what was read. */
export const withPressed = <H extends { devices?: HomeDevice[] | null }>(
  home: H,
  id: string,
  action: HomeAction,
  value?: number,
): H => ({
  ...home,
  devices: home.devices?.map((d) => (d.id === id ? pressed(d, action, value) : d)),
});

const MOVING = ["opening", "closing", "locking", "unlocking", "buffering"];

/** When it is read again, from what was read. */
export function readAgainIn(home: Home | HomeDevices | undefined): number {
  if (!home) return LATER_MS;
  // One system that does not answer does not slow down what the others show.
  if ("hubs" in home ? home.hubs.every((h) => h.problem) : home.problem) return LATER_MS;
  return home.devices?.some((d) => MOVING.includes(d.state)) ? MOVING_MS : READ_MS;
}

/** Between what a heating is set, and by how much. */
export function degreesOf(device: Pick<HomeDevice, "least" | "most" | "step">) {
  const step = device.step && device.step > 0 ? device.step : 0.5;
  return { least: device.least ?? 5, most: device.most ?? 35, step };
}

/** One step warmer or colder, without the crumbs of a sum of decimals; `null` at the end of its range. */
export function warmer(device: HomeDevice, by: 1 | -1): number | null {
  const { least, most, step } = degreesOf(device);
  if (device.target === null || device.target === undefined) return null;
  const next = Number((device.target + by * step).toFixed(2));
  return next < least || next > most ? null : next;
}

/** What the web and the phone say a device with: their catalogs, and the numbers and dates of their language. */
export interface HomeSpeech {
  state: (word: HomeWord) => string;
  /** What it is now, beside what was asked of it. */
  now: (degrees: string) => string;
  /** That it asks for a code. */
  code: () => string;
  number: (n: number, options: { maximumFractionDigits?: number; style?: "percent" }) => string;
  date: (at: Date) => string;
}

/** A figure is never cut from its unit at the end of a line. */
const withUnit = (figure: string, unit: string) => `${figure}\u00a0${unit}`;

export function degreesSaid(n: number, unit: string | null | undefined, { number }: HomeSpeech): string {
  const said = number(n, { maximumFractionDigits: 1 });
  return unit ? withUnit(said, unit) : `${said}°`;
}

function figureOf({ state, unit, class: what }: HomeDevice, speech: HomeSpeech): string {
  const at = what === "timestamp" ? Date.parse(state) : Number.NaN;
  if (!Number.isNaN(at)) return speech.date(new Date(at));
  const n = state.trim() === "" ? Number.NaN : Number(state);
  if (!Number.isFinite(n)) return state;
  const said = speech.number(n, { maximumFractionDigits: 2 });
  return unit ? withUnit(said, unit) : said;
}

/** What a device says now: a word, a figure with its unit, what is played. Empty for what only has a name, as a scene. */
export function saidOf(device: HomeDevice, speech: HomeSpeech): string {
  const word = wordOf(device);
  const state = word && speech.state(word);
  if (device.code) return state ? `${state} · ${speech.code()}` : speech.code();
  if (device.kind === "climate" && typeof device.current === "number") {
    const now = speech.now(degreesSaid(device.current, device.unit, speech));
    return state ? `${state} · ${now}` : now;
  }
  if (!state) return device.kind === "sensor" || device.kind === "person" ? figureOf(device, speech) : "";
  if (device.playing && word !== "off") return `${state} · ${device.playing}`;
  const level = isActive(device) && device.kind !== "media_player" && device.level;
  return level ? `${state} · ${speech.number(level / 100, { style: "percent" })}` : state;
}

/** The order of the devices of a room: what is pressed most, first. */
const ORDER: readonly HomeDeviceKind[] = [
  "scene",
  "light",
  "cover",
  "climate",
  "lock",
  "media_player",
  "switch",
  "fan",
  "humidifier",
  "valve",
  "script",
  "button",
  "person",
  "binary_sensor",
  "sensor",
];

/** What somebody looks for in a room among all that its sensors say: the air, and what is open, moves or leaks. */
const TOLD_FIRST = new Set([
  "temperature",
  "humidity",
  "carbon_dioxide",
  "pm25",
  "aqi",
  "door",
  "window",
  "garage_door",
  "opening",
  "lock",
  "motion",
  "occupancy",
  "presence",
  "moisture",
  "smoke",
  "gas",
  "carbon_monoxide",
]);

const isFirst = ({ kind, class: what }: HomeDevice) =>
  (kind !== "sensor" && kind !== "binary_sensor") || TOLD_FIRST.has(what ?? "");

export interface HomeRoom {
  /** `null` for what is in no room. */
  name: string | null;
  devices: HomeDevice[];
  /** Its other sensors: a battery, a signal, a counter. */
  more: HomeDevice[];
}

const plain = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** The devices by room, in the order of a list; `typed`: only those whose name or room has all of its words. */
export function roomsOf(devices: readonly HomeDevice[], typed: string, locale?: string): HomeRoom[] {
  const words = plain(typed).split(/\s+/).filter(Boolean);
  const sorted = new Intl.Collator(locale, { numeric: true });
  const rooms = new Map<string | null, HomeRoom>();
  const found = devices.filter((d) => {
    const said = plain(`${d.name} ${d.room ?? ""}`);
    return words.every((w) => said.includes(w));
  });
  const inOrder = found.sort(
    (a, b) => ORDER.indexOf(a.kind) - ORDER.indexOf(b.kind) || sorted.compare(a.name, b.name),
  );
  for (const d of inOrder) {
    const name = d.room ?? null;
    const room = rooms.get(name) ?? { name, devices: [], more: [] };
    // What was looked for is shown, whatever it is.
    (words.length > 0 || isFirst(d) ? room.devices : room.more).push(d);
    rooms.set(name, room);
  }
  return [...rooms.values()].sort((a, b) =>
    a.name === null ? 1 : b.name === null ? -1 : sorted.compare(a.name, b.name),
  );
}

/** The names of the rooms there are, for the list a device is put in. */
export const roomNames = (devices: readonly HomeDevice[]): string[] =>
  [...new Set(devices.flatMap((d) => d.room ?? []))].sort(new Intl.Collator().compare);

/** The lights that are on. */
export const lit = (devices: readonly HomeDevice[]): number =>
  devices.filter((d) => d.kind === "light" && d.state === "on").length;
