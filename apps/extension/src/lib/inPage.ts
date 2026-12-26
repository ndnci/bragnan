// Pieces of patterns. cspell:ignore bcvv bcvc
/**
 * What runs inside a page (ADR-0169), in the world of the extension: the page cannot call it nor change it. The browser
 * sends each function alone (`scripting.executeScript`): it uses nothing from outside of itself.
 *
 * What the person writes in a field for a password, a code or a bank card is never read, and nothing is written there.
 */

/** Something of the page that can be pressed, filled or chosen. */
export interface Item {
  number: number;
  kind: string;
  name: string;
  holds?: string;
}

export interface Seen {
  title: string;
  address: string;
  text: string;
  items: Item[];
  more: boolean;
}

/** Why nothing was done, as `crates/computer` names it (answer.rs, `Failed`). */
export type Refused = "missing" | "changed" | "private" | "system";

/** What the last look keeps in the page, for what is done next. */
interface Looked {
  items: Map<number, WeakRef<Element>>;
  nameOf: (e: Element) => string;
  secret: (e: Element) => boolean;
}

/** Reads the page, and numbers what can be used in it: `most` things at once. */
export function readPage(most: number): Seen {
  const clean = (s: string | null | undefined) => (s ?? "").replace(/\s+/g, " ").trim().slice(0, 300);
  const secret = (e: Element) => {
    if (!(e instanceof HTMLInputElement)) return false;
    const hints = `${e.autocomplete} ${e.name} ${e.id}`.toLowerCase();
    return (
      e.type === "password" ||
      /one-time-code|cc-|password|passcode|\botp\b|\bcvv\b|\bcvc\b|card-?number|\biban\b/.test(hints)
    );
  };
  const nameOf = (e: Element): string => {
    const by = (e.getAttribute("aria-labelledby") ?? "")
      .split(/\s+/)
      .map((id) => (id ? document.getElementById(id)?.textContent : ""))
      .join(" ");
    const labels =
      "labels" in e ? [...((e as HTMLInputElement).labels ?? [])].map((l) => l.textContent).join(" ") : "";
    const input = e instanceof HTMLInputElement;
    const pressed = input && ["submit", "button", "reset"].includes(e.type);
    const written = input || e instanceof HTMLTextAreaElement;
    return (
      clean(e.getAttribute("aria-label")) ||
      clean(by) ||
      clean(labels) ||
      (pressed ? clean(e.value) : "") ||
      (written ? clean(e.placeholder) : "") ||
      (written || e instanceof HTMLSelectElement ? "" : clean((e as HTMLElement).innerText)) ||
      clean(e.querySelector("img[alt]")?.getAttribute("alt")) ||
      clean(e.getAttribute("title")) ||
      clean(e.getAttribute("name"))
    );
  };
  const kindOf = (e: Element): string => {
    if (secret(e)) return "private field";
    const role = e.getAttribute("role");
    if (role && /^[a-z]{2,20}$/.test(role)) return role;
    if (e instanceof HTMLAnchorElement) return "link";
    if (e instanceof HTMLSelectElement) return "list";
    if (e instanceof HTMLTextAreaElement) return "field";
    if (e instanceof HTMLInputElement) {
      if (["checkbox", "radio"].includes(e.type)) return e.type;
      return ["submit", "button", "reset", "image"].includes(e.type) ? "button" : "field";
    }
    return (e as HTMLElement).isContentEditable ? "field" : "button";
  };
  const holdsOf = (e: Element): string | undefined => {
    if (secret(e)) return undefined;
    if (e instanceof HTMLSelectElement) {
      const all = [...e.options].map((o) => clean(o.label)).filter(Boolean);
      const more = all.length > 40 ? " | …" : "";
      return `${clean(e.selectedOptions[0]?.label)} (choices: ${all.slice(0, 40).join(" | ")}${more})`;
    }
    if (e instanceof HTMLInputElement) {
      if (["checkbox", "radio"].includes(e.type)) return e.checked ? "ticked" : "not ticked";
      return kindOf(e) === "field" ? clean(e.value) || undefined : undefined;
    }
    if (e instanceof HTMLTextAreaElement) return clean(e.value) || undefined;
    return (e as HTMLElement).isContentEditable
      ? clean((e as HTMLElement).innerText) || undefined
      : undefined;
  };
  const used =
    "a[href], button, input:not([type=hidden]), select, textarea, summary, [contenteditable=''], " +
    "[contenteditable=true], [role=button], [role=link], [role=checkbox], [role=radio], [role=switch], " +
    "[role=tab], [role=menuitem], [role=option], [role=combobox]";
  const shows = (e: Element) => {
    const r = e.getBoundingClientRect();
    return (
      r.width > 0 && r.height > 0 && e.checkVisibility({ opacityProperty: true, visibilityProperty: true })
    );
  };
  const all = [...document.querySelectorAll(used)].filter((e) => shows(e) && !e.matches(":disabled"));
  // From what the person would see first: what is above it comes back by scrolling up.
  const first = Math.max(
    0,
    all.findIndex((e) => e.getBoundingClientRect().bottom > 0),
  );
  const from = all.length > most ? Math.min(first, all.length - most) : 0;
  const kept = all.slice(from, from + most);
  const looked: Looked = { items: new Map(kept.map((e, i) => [i + 1, new WeakRef(e)])), nameOf, secret };
  (globalThis as unknown as { bragnanLooked?: Looked }).bragnanLooked = looked;
  return {
    title: document.title,
    address: location.href,
    text: (document.body?.innerText ?? "").slice(0, 1_000_000),
    items: kept.map((e, i) => ({ number: i + 1, kind: kindOf(e), name: nameOf(e), holds: holdsOf(e) })),
    more: all.length > kept.length,
  };
}

/** Does one thing in the page, on what the last look at it numbered. Null when it was done, or why nothing was. */
export function actInPage(act: {
  act: string;
  item?: number;
  name?: string;
  text?: string;
  send?: boolean;
  choice?: string;
  up?: boolean;
}): Refused | null {
  if (act.act === "back") {
    history.back();
    return null;
  }
  if (act.act === "scroll") {
    window.scrollBy({ top: (act.up ? -0.85 : 0.85) * window.innerHeight, behavior: "instant" });
    return null;
  }
  const looked = (globalThis as unknown as { bragnanLooked?: Looked }).bragnanLooked;
  // Another page since the last look.
  if (!looked) return "changed";
  const e = looked.items.get(act.item ?? 0)?.deref();
  if (!e) return "missing";
  if (!e.isConnected || looked.nameOf(e) !== act.name) return "changed";
  if (e.matches(":disabled")) return "missing";
  const { secret } = looked;
  /** A form that holds what only the person writes is sent by the person. */
  const kept = (form: HTMLFormElement | null) =>
    !!form && [...form.elements].some((f) => secret(f) && (f as HTMLInputElement).value !== "");
  const html = e as HTMLElement;
  const told = (what: string) => e.dispatchEvent(new Event(what, { bubbles: true }));
  html.scrollIntoView({ block: "center", behavior: "instant" });
  if (act.act === "press") {
    const sends =
      (e instanceof HTMLButtonElement && e.type === "submit") ||
      (e instanceof HTMLInputElement && ["submit", "image"].includes(e.type));
    if (secret(e) || (sends && kept((e as HTMLButtonElement).form))) return "private";
    html.focus();
    html.click();
    return null;
  }
  if (act.act === "choose") {
    if (!(e instanceof HTMLSelectElement)) return "missing";
    const label = (o: HTMLOptionElement) => o.label.replace(/\s+/g, " ").trim().slice(0, 300);
    const at = [...e.options].findIndex((o) => !o.disabled && label(o) === act.choice);
    if (at < 0) return "missing";
    e.selectedIndex = at;
    told("input");
    told("change");
    return null;
  }
  if (act.act !== "fill") return "system";
  if (secret(e)) return "private";
  const text = act.text ?? "";
  html.focus();
  if (e instanceof HTMLInputElement || e instanceof HTMLTextAreaElement) {
    const other = ["checkbox", "radio", "file", "submit", "button", "reset", "image", "range", "color"];
    if (e.readOnly || other.includes(e.type)) return "missing";
    // By the browser's own setter: a page made with a framework hears the change as when somebody types.
    const type = e instanceof HTMLInputElement ? HTMLInputElement : HTMLTextAreaElement;
    Object.getOwnPropertyDescriptor(type.prototype, "value")?.set?.call(e, text);
    told("input");
    told("change");
  } else if (html.isContentEditable) {
    getSelection()?.selectAllChildren(html);
    document.execCommand("insertText", false, text);
  } else {
    return "missing";
  }
  if (!act.send) return null;
  const form = "form" in e ? (e as HTMLInputElement).form : null;
  if (kept(form)) return "private";
  const enter = { key: "Enter", code: "Enter", bubbles: true, cancelable: true };
  const goes = html.dispatchEvent(new KeyboardEvent("keydown", enter));
  html.dispatchEvent(new KeyboardEvent("keyup", enter));
  if (goes && form) form.requestSubmit();
  return null;
}

/** Says on the page that Bragnan uses it, with a way to stop it. It goes away by itself after `lasts`. */
export function markPage(words: { using: string; stop: string; rtl: boolean }, lasts: number): void {
  const world = globalThis as unknown as { bragnanMark?: { host: HTMLElement; timer: number } };
  if (world.bragnanMark) {
    clearTimeout(world.bragnanMark.timer);
    world.bragnanMark.host.remove();
  }
  const host = document.createElement("div");
  host.setAttribute("data-bragnan-mark", "");
  host.style.cssText =
    "all:initial;position:fixed;z-index:2147483647;inset:0;pointer-events:none;border:3px solid #7c5cff;";
  // Closed: the page cannot read it, nor press its button.
  const root = host.attachShadow({ mode: "closed" });
  const bar = document.createElement("div");
  bar.dir = words.rtl ? "rtl" : "ltr";
  bar.style.cssText =
    "position:fixed;top:10px;left:50%;transform:translateX(-50%);display:flex;gap:10px;align-items:center;" +
    "pointer-events:auto;padding-block:6px;padding-inline:14px 6px;border-radius:999px;background:#17151f;" +
    "color:#fff;font:600 13px/1.4 system-ui,sans-serif;box-shadow:0 6px 24px rgb(0 0 0/.35)";
  const said = document.createElement("span");
  said.textContent = words.using;
  const stop = document.createElement("button");
  stop.textContent = words.stop;
  stop.style.cssText =
    "all:unset;cursor:pointer;padding:4px 12px;border-radius:999px;background:#fff;color:#17151f;font:inherit";
  stop.addEventListener("click", (event) => {
    // Only a hand presses it, never a script of the page.
    if (!event.isTrusted) return;
    const own = globalThis as unknown as { chrome: { runtime: { sendMessage(m: unknown): void } } };
    own.chrome.runtime.sendMessage({ bragnan: "stop" });
    host.remove();
  });
  bar.append(said, stop);
  root.append(bar);
  document.documentElement.append(host);
  world.bragnanMark = { host, timer: window.setTimeout(() => host.remove(), lasts) };
}
