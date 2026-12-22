"use client";

import { create } from "zustand";
import { menuItems } from "./menu";
import { settingsTabs } from "./settingsTabs";
import { useUi, type PanelId } from "./store";

/**
 * Single controls a guide can point at, with the panel they are in (none: the home screen) and the
 * message that names them. The element carries the same id in `data-guide`. `show_in_app`
 * (crates/agent/src/tools/show.rs) offers exactly these, the menu items and the sections.
 */
export const controls: Record<string, { panel?: PanelId; label: string }> = {
  sphere: { label: "guide.places.sphere" },
  composer: { label: "composer.label" },
  attach: { label: "composer.attach" },
  voice: { label: "composer.mic" },
  search: { label: "search.trigger" },
  inbox: { label: "inbox.title" },
  avatar: { label: "guide.places.avatar" },
  "requests.find": { panel: "requests", label: "allRequests.way" },
  "files.upload": { panel: "files", label: "files.upload" },
  "memory.add": { panel: "memory", label: "memory.add.title" },
  "tasks.add": { panel: "tasks", label: "tasks.new" },
  "vault.add": { panel: "vault", label: "vault.new" },
  "automations.add": { panel: "automations", label: "automations.new" },
};

export type Place =
  | { on: "home"; label: string }
  | { on: "menu"; label: string }
  | { on: "panel"; panel: PanelId; label: string }
  | { on: "section"; section: string; label: string };

/** Where a place is, or nothing when the app has no such place. */
export function findPlace(id: string): Place | null {
  const [kind, name] = id.split(/\.(.*)/s);
  if (kind === "menu" && menuItems.some((m) => m.id === name))
    return { on: "menu", label: `menu.items.${name}.label` };
  if (kind === "section" && settingsTabs.some((s) => s.id === name))
    return { on: "section", section: name!, label: `settings.tabs.${name}` };
  const control = Object.hasOwn(controls, id) ? controls[id]! : null;
  if (!control) return null;
  return control.panel
    ? { on: "panel", panel: control.panel, label: control.label }
    : { on: "home", label: control.label };
}

/** Brings a place on screen: the right panel, section or menu, or the home screen. */
export function openPlace(id: string) {
  const place = findPlace(id);
  if (!place) return;
  const ui = useUi.getState();
  ui.setInboxOpen(false);
  ui.setAvatarOpen(false);
  if (place.on === "section") ui.openSettings(place.section);
  else if (place.on === "panel") {
    if (ui.panel !== place.panel) ui.openPanel(place.panel);
  } else {
    ui.closePanel();
    ui.setMenuOpen(place.on === "menu");
  }
}

export interface GuideStep {
  place: string;
  /** What the agent wrote; without it the words of the tour (`guide.tour.<words>`). */
  text?: string;
  words?: string;
}

/** The first visit: what the app is, by doing it. */
export const tour: GuideStep[] = [
  { place: "sphere", words: "sphere" },
  { place: "menu.memory", words: "menu" },
  { place: "avatar", words: "avatar" },
  { place: "inbox", words: "inbox" },
  { place: "section.general", words: "account" },
  { place: "voice", words: "voice" },
  { place: "composer", words: "composer" },
];

const DONE = "bragnan.guide.done";

/** Whether the tour was finished or dismissed on this device. */
export function tourDone(): boolean {
  try {
    return localStorage.getItem(DONE) === "1";
  } catch {
    return false;
  }
}

interface GuideState {
  steps: GuideStep[];
  at: number;
  /** Shows these steps; places this app does not have are left out. */
  start: (steps: GuideStep[]) => void;
  go: (at: number) => void;
  stop: () => void;
}

export const useGuide = create<GuideState>((set, get) => ({
  steps: [],
  at: 0,
  start: (steps) => {
    const known = steps.filter((s) => findPlace(s.place));
    if (known[0]) openPlace(known[0].place);
    set({ steps: known, at: 0 });
  },
  go: (at) => {
    const { steps, stop } = get();
    const step = steps[at];
    if (!step) return stop();
    openPlace(step.place);
    set({ at });
  },
  stop: () => {
    // Leaving the tour, at any step, is an answer: it does not come back by itself.
    if (get().steps.some((s) => s.words)) {
      try {
        localStorage.setItem(DONE, "1");
      } catch {
        /* storage unavailable: the tour shows again next time */
      }
    }
    set({ steps: [], at: 0 });
  },
}));

export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** Room between the place and the edge of the light (pixels). */
const PADDING = 8;
const MARGIN = 12;
const GAP = 14;

/** The lit area around a place, kept inside the screen. */
export function spotlight(target: Rect, screen: { width: number; height: number }): Rect {
  const left = Math.max(target.left - PADDING, 4);
  const top = Math.max(target.top - PADDING, 4);
  const right = Math.min(target.left + target.width + PADDING, screen.width - 4);
  const bottom = Math.min(target.top + target.height + PADDING, screen.height - 4);
  return { left, top, width: Math.max(right - left, 0), height: Math.max(bottom - top, 0) };
}

/**
 * Where the words go: beside the light where there is the most room, preferring below then above,
 * never outside the screen. Without a light, in the middle.
 */
export function cardPosition(
  light: Rect | null,
  card: { width: number; height: number },
  screen: { width: number; height: number },
): { left: number; top: number } {
  const clamp = (v: number, size: number, max: number) =>
    Math.min(Math.max(v, MARGIN), Math.max(max - size - MARGIN, MARGIN));
  if (!light) return { left: (screen.width - card.width) / 2, top: (screen.height - card.height) / 2 };
  const centerX = light.left + light.width / 2 - card.width / 2;
  const centerY = light.top + light.height / 2 - card.height / 2;
  const sides = [
    {
      room: screen.height - (light.top + light.height) - card.height,
      left: centerX,
      top: light.top + light.height + GAP,
    },
    { room: light.top - card.height, left: centerX, top: light.top - GAP - card.height },
    {
      room: screen.width - (light.left + light.width) - card.width,
      left: light.left + light.width + GAP,
      top: centerY,
    },
    { room: light.left - card.width, left: light.left - GAP - card.width, top: centerY },
  ];
  const needed = GAP + MARGIN;
  const best = sides.find((s) => s.room >= needed) ?? sides.reduce((a, b) => (b.room > a.room ? b : a));
  return {
    left: clamp(best.left, card.width, screen.width),
    top: clamp(best.top, card.height, screen.height),
  };
}

/** The whole screen minus a rounded rectangle, for `clip-path`: clicks go through the hole too. */
export function holePath(light: Rect, screen: { width: number; height: number }, radius = 16): string {
  const r = Math.max(Math.min(radius, light.width / 2, light.height / 2), 0);
  const { left: x, top: y, width: w, height: h } = light;
  const n = (v: number) => v.toFixed(1);
  return (
    `M0 0H${n(screen.width)}V${n(screen.height)}H0Z` +
    `M${n(x + r)} ${n(y)}H${n(x + w - r)}A${n(r)} ${n(r)} 0 0 1 ${n(x + w)} ${n(y + r)}` +
    `V${n(y + h - r)}A${n(r)} ${n(r)} 0 0 1 ${n(x + w - r)} ${n(y + h)}` +
    `H${n(x + r)}A${n(r)} ${n(r)} 0 0 1 ${n(x)} ${n(y + h - r)}` +
    `V${n(y + r)}A${n(r)} ${n(r)} 0 0 1 ${n(x + r)} ${n(y)}Z`
  );
}

/** The corners of the light follow those of the element: round around the sphere. */
function corners(el: HTMLElement, light: Rect): number {
  const radius = getComputedStyle(el).borderTopLeftRadius;
  const most = Math.min(light.width, light.height) / 2;
  return radius.endsWith("%") ? most : Math.min(Math.max(parseFloat(radius) || 0, 8) + PADDING, most);
}

/** The element of a place, when it is on screen (a closed menu keeps its items hidden). */
export function placeElement(id: string): HTMLElement | null {
  for (const el of document.querySelectorAll<HTMLElement>(`[data-guide="${CSS.escape(id)}"]`)) {
    const r = el.getBoundingClientRect();
    if (r.width > 0 && r.height > 0 && !el.closest('[aria-hidden="true"]')) return el;
  }
  return null;
}

/** How long a place may take to appear (a panel loads its code) before saying it is not there. */
const PATIENCE_MS = 4000;

/**
 * Follows a place frame by frame (the menu turns, panels move, the window is resized) and draws
 * the dark veil, the ring and the card. Returns the function that stops it.
 */
export function follow(
  id: string,
  nodes: { veil: HTMLElement; ring: HTMLElement; card: HTMLElement },
  on: { found: () => void; missing: () => void },
): () => void {
  const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const started = performance.now();
  let frame = 0;
  let seen = false;
  let told = false;
  let light: Rect | null = null;
  let last = started;
  const draw = (now: number) => {
    frame = requestAnimationFrame(draw);
    const screen = { width: window.innerWidth, height: window.innerHeight };
    const el = placeElement(id);
    if (el && !seen) {
      seen = true;
      el.scrollIntoView({ block: "nearest", inline: "nearest" });
      on.found();
    }
    if (!el && !seen && !told && now - started > PATIENCE_MS) {
      told = true;
      on.missing();
    }
    const { veil, ring, card } = nodes;
    const goal = el ? spotlight(el.getBoundingClientRect(), screen) : null;
    if (goal) {
      // From the previous place to this one in a smooth move; from nowhere, it closes in.
      light ??= readLight(veil) ?? {
        left: goal.left - 60,
        top: goal.top - 60,
        width: goal.width + 120,
        height: goal.height + 120,
      };
      const k = still ? 1 : 1 - Math.exp(-(now - last) / 70);
      const mix = (a: number, b: number) => (Math.abs(b - a) < 0.4 ? b : a + (b - a) * k);
      light = {
        left: mix(light.left, goal.left),
        top: mix(light.top, goal.top),
        width: mix(light.width, goal.width),
        height: mix(light.height, goal.height),
      };
      const radius = corners(el!, light);
      veil.style.clipPath = `path(evenodd, "${holePath(light, screen, radius)}")`;
      ring.style.borderRadius = `${radius}px`;
      veil.dataset.light = [light.left, light.top, light.width, light.height].join(" ");
      ring.style.transform = `translate(${light.left}px, ${light.top}px)`;
      ring.style.width = `${light.width}px`;
      ring.style.height = `${light.height}px`;
    } else {
      veil.style.clipPath = "";
    }
    ring.style.opacity = goal ? "1" : "0";
    last = now;
    // Nothing to say yet: the words appear with the place they are about.
    const ready = !!goal || told;
    card.style.opacity = ready ? "1" : "0";
    const at = cardPosition(goal, { width: card.offsetWidth, height: card.offsetHeight }, screen);
    card.style.transform = `translate(${Math.round(at.left)}px, ${Math.round(at.top)}px)`;
  };
  frame = requestAnimationFrame(draw);
  return () => cancelAnimationFrame(frame);
}

function readLight(veil: HTMLElement): Rect | null {
  const v = veil.dataset.light?.split(" ").map(Number);
  return v?.length === 4 ? { left: v[0]!, top: v[1]!, width: v[2]!, height: v[3]! } : null;
}
