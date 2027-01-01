// The menu of a right-click (ADR-0275): what can be done with the thing under the pointer, read from the buttons that thing already
// has. So it is everywhere, and never does anything another way than its button: same question before, same reason when it is off.

import type { ReactNode } from "react";

/** Something to do, as the menu shows it. */
export interface Act {
  id: string;
  label: string;
  /** What it does, when its name alone does not say it. */
  hint?: string;
  /** The drawing of its button. */
  icon?: Element;
  /** The same, for what has no button on the row. */
  sign?: ReactNode;
  /** The keys that do it, written as on this computer. */
  keys?: string;
  /** A line before it: another kind of thing to do. */
  line?: boolean;
  /** It deletes, or takes something away. */
  danger?: boolean;
  /** Why it cannot be done now. */
  off?: string;
  /** A switch or a tick: whether it is on. */
  on?: boolean;
  run?: () => void;
  /** Its own menu, instead of something to do. */
  acts?: Act[];
}

/** What a thing offers besides its own buttons (lib/thing.ts), read when its menu opens. */
export const moreActs = new WeakMap<Element, () => Act[]>();

export interface Thing {
  element: Element;
  /** Its own name, at the top of the menu. */
  name: string;
  acts: Act[];
}

/** What has a menu of its own: a row, a card, and what says that it is one. */
const THINGS = "li, tr, article, [data-thing]";
/** The browser's menu is the useful one there: spelling, pasting, saving a picture, opening a link of another site. */
const BROWSERS =
  "input:not([type=checkbox], [type=radio]), textarea, select, [contenteditable=true], [contenteditable=''], video, audio, iframe, .cm-editor, [data-browser-menu]";
const CONTROLS = "button, a[href], [role=switch], input[type=checkbox]";
/** Not something to do with the thing: a choice in a list or a form, a tab, a part of its text. */
const NOT_ACTS =
  "form, [role=tablist], [role=radiogroup], [role=listbox], [role=combobox], [aria-haspopup=listbox], [role=option], .markdown, [aria-hidden=true], [data-no-act]";

/** On one line, with the spaces that keep a sign beside its word, as French writes them. */
const words = (text: string | null | undefined) => (text ?? "").replace(/[^\S\u00a0\u202f]+/g, " ").trim();

/** A link of another site keeps the menu of the browser; one to a screen of Bragnan has ours. */
const outside = (link: HTMLAnchorElement) =>
  link.origin !== window.location.origin || link.hasAttribute("download") || link.target === "_blank";

/** Whether the browser keeps its own menu here. */
export function browsersOwn(target: Element, selection = window.getSelection()): boolean {
  if (target.closest(BROWSERS)) return true;
  const link = target.closest<HTMLAnchorElement>("a[href]");
  if (link && outside(link)) return true;
  if (target.closest(".markdown") && target.matches("img, a[href] *")) return true;
  return (
    !!selection &&
    !selection.isCollapsed &&
    !!words(selection.toString()) &&
    selection.getRangeAt(0).intersectsNode(target)
  );
}

const seen = (el: Element) =>
  el.checkVisibility?.({ visibilityProperty: true, opacityProperty: false }) ?? true;

/** What is written on it, unless it is only a number or a sign. */
function saidOn(el: Element): string {
  const text = words(el.textContent);
  return /\p{L}{2}/u.test(text) || /\p{Lo}/u.test(text) ? text : "";
}

/** The press that opens the thing: all of its words are in it. */
const opens = (el: Element) => el.matches(".text-start, [data-open]");

/** Red, as Mantine colours what deletes. */
const isDanger = (el: Element) =>
  /-red-/.test(el.getAttribute("style") ?? "") || el.hasAttribute("data-danger");

function actOf(el: HTMLElement, id: string, says: { open: string; close: string }): Act | null {
  const input = el instanceof HTMLInputElement ? el : null;
  const shown = input ? (input.labels?.[0] ?? input) : el;
  if (!seen(shown)) return null;
  // Waiting for the server: it is not to be pressed a second time.
  if (el.matches("[data-loading], [aria-busy=true]")) return null;
  const off = el.closest<HTMLElement>("[data-disabled-reason]")?.dataset.disabledReason;
  const disabled = el.matches(":disabled, [aria-disabled=true], [data-disabled]");
  if (disabled && !off) return null;
  const open = opens(el);
  const label = open
    ? el.getAttribute("aria-expanded") === "true"
      ? says.close
      : says.open
    : words(el.dataset.does) ||
      saidOn(shown) ||
      words(el.getAttribute("aria-label")) ||
      words(shown.textContent);
  if (!label) return null;
  const pressed =
    el.getAttribute("aria-pressed") ?? (el.matches("[role=switch]") ? el.getAttribute("aria-checked") : null);
  return {
    id,
    label,
    hint: el.closest<HTMLElement>("[data-info]")?.dataset.info,
    icon: open ? undefined : (el.querySelector("svg") ?? undefined),
    danger: isDanger(el),
    off: disabled ? off : undefined,
    on: input ? input.checked : pressed === null ? undefined : pressed === "true",
    run: () => el.click(),
  };
}

function nameOf(el: Element): string {
  const own = (el as HTMLElement).dataset.thing;
  if (own) return own;
  const title = el.querySelector(
    "[data-name], h2, h3, h4, strong, .font-semibold, .font-medium, .text-start .truncate, .truncate",
  );
  return words(title?.textContent);
}

/** What the buttons in `el` do, but for those of another thing inside it. */
export function actsIn(el: Element, says: { open: string; close: string }): Act[] {
  const known = new Set<string>();
  return [...el.querySelectorAll<HTMLElement>(CONTROLS)].flatMap((control, i) => {
    if (control.closest(THINGS) !== el.closest(THINGS)) return [];
    // What is set aside for now, as the inside of a widget while its page is arranged, is not to be used.
    if (control.closest("[inert]")) return [];
    const not = control.closest(NOT_ACTS);
    if (not && el.contains(not)) return [];
    const act = actOf(control, String(i), says);
    if (!act || known.has(act.label)) return [];
    known.add(act.label);
    return [act];
  });
}

/** The thing under the pointer: the nearest one with something to do. */
export function thingAt(target: Element, says: { open: string; close: string }): Thing | null {
  for (let el = target.closest(THINGS); el; el = el.parentElement?.closest(THINGS) ?? null) {
    // A line of a list somebody wrote is not a thing.
    if (el.closest(".markdown")) continue;
    const acts = [...actsIn(el, says), ...(moreActs.get(el)?.() ?? [])];
    if (acts.length) return { element: el, name: nameOf(el), acts };
  }
  return null;
}

/** What opens it first, then the rest as on screen, and what deletes at the end. */
export function inGroups(acts: Act[], openLabels: string[]): Act[][] {
  const first = acts.filter((a) => openLabels.includes(a.label));
  const rest = acts.filter((a) => !first.includes(a));
  return [first, rest.filter((a) => !a.danger), rest.filter((a) => a.danger)].filter((g) => g.length > 0);
}

/** What the place itself offers: the buttons at the top of the card under the pointer, or else of the window or the screen. */
export function placeAt(target: Element, says: { open: string; close: string }): Thing | null {
  const place = (el: Element, bar: Element | null): Thing | null => {
    const acts = bar ? actsIn(bar, says) : [];
    // The title of a window has a line of explanation under its name.
    const title = el.querySelector("h2, h3");
    // A screen made of cards, as a page of widgets, says its own name: its first title is that of a card.
    const name =
      bar?.closest<HTMLElement>("[data-place]")?.dataset.place ??
      words((title?.querySelector("[data-name]") ?? title)?.textContent);
    return acts.length ? { element: el, name, acts } : null;
  };
  // The card under the pointer, or the one it is in: a widget of a page that offers nothing leaves the place to its page.
  for (let card = target.closest("section"); card; card = card.parentElement?.closest("section") ?? null) {
    const own = place(card, card.querySelector(":scope > * > [data-place-acts]"));
    if (own) return own;
  }
  const screen = target.closest("[role=dialog], main");
  return screen && place(screen, screen.querySelector("[data-place-acts=screen]"));
}
