// The demo's data while the page is open: the recorded answers, changed in place by the writes.

import { isItem, type Contract, type Item } from "./contract";

export interface Entry {
  status: number;
  type: string;
  /** Parsed JSON, or text for anything else. */
  body: unknown;
}

const JSON_TYPE = "application/json";

/** Calls `visit` on every object of a value, with the list that holds it when one does. */
function walk(
  value: unknown,
  visit: (item: Item, list: unknown[] | null) => void,
  list: unknown[] | null = null,
) {
  if (Array.isArray(value)) {
    for (const v of [...(value as unknown[])]) walk(v, visit, value as unknown[]);
  } else if (isItem(value)) {
    visit(value, list);
    for (const v of Object.values(value)) walk(v, visit);
  }
}

export class State {
  readonly entries = new Map<string, Entry>();

  constructor(
    readonly contract: Contract,
    /** The time, as the API writes it. */
    readonly now: () => string,
    readonly uuid: () => string,
    /** A recorded text as the page shows it, in its language. */
    readonly shown: (text: string) => string = (text) => text,
  ) {}

  /** Every recorded answer for this path, whatever its query. */
  keysOf(path: string): string[] {
    return [...this.entries.keys()].filter((k) => k === `GET ${path}` || k.startsWith(`GET ${path}?`));
  }

  /** The object a path answers (the first, when it was recorded with several queries). */
  object(path: string): Item | null {
    for (const k of this.keysOf(path)) {
      const body = this.entries.get(k)?.body;
      if (isItem(body)) return body;
    }
    return null;
  }

  put(path: string, body: unknown) {
    this.entries.set(`GET ${path}`, { status: 200, type: JSON_TYPE, body });
  }

  /** Every object of the demo named `id`, by its own id or by the name the path gives it. */
  named(id: string, name = "id"): Item[] {
    const found: Item[] = [];
    for (const e of this.entries.values()) {
      walk(e.body, (item) => {
        if (item.id === id || item[name] === id) found.push(item);
      });
    }
    return found;
  }

  /** Changes every object named `id`: only the fields each one has. */
  change(id: string, patch: Item, name = "id"): Item[] {
    const found = this.named(id, name);
    for (const item of found) {
      for (const [k, v] of Object.entries(patch)) if (k in item) item[k] = v;
      if ("updated_at" in item) item.updated_at = this.now();
    }
    return found;
  }

  /** Takes an object out of every list that holds it, and answers it. */
  drop(id: string, name = "id"): Item | null {
    let dropped: Item | null = null;
    for (const e of this.entries.values()) {
      walk(e.body, (item, list) => {
        if (list === null || (item.id !== id && item[name] !== id)) return;
        list.splice(list.indexOf(item), 1);
        dropped = item;
      });
    }
    return dropped;
  }

  /** A new object of the API: what was sent, and an empty value for the rest. */
  make(schema: string, fields: Item): Item {
    const s = this.contract.schema(schema);
    const at = this.now();
    const { properties } = this.contract.fields(s);
    const item: Item = { ...(this.contract.blank(s) as Item) };
    if ("id" in properties) item.id = this.uuid();
    for (const k of ["created_at", "updated_at", "observed_at", "last_active_at"]) {
      if (k in properties) item[k] = at;
    }
    if ("workspace_id" in properties) item.workspace_id = this.workspace();
    return { ...item, ...this.contract.known(s, fields) };
  }

  /** An id for something the demo makes by itself. */
  id(): string {
    return this.uuid();
  }

  /** The person's own space, where things go when no other is named. */
  workspace(): string {
    const spaces = this.object("/api/v1/me")?.workspaces;
    const first = Array.isArray(spaces) ? (spaces as unknown[])[0] : undefined;
    return isItem(first) && typeof first.id === "string" ? first.id : "";
  }

  /**
   * Puts an item in the recorded lists of a path that would hold it, each by its own filters, and
   * takes it out of the others. `field` names the list when the answer is an object.
   */
  file(path: string, item: Item, field = "items") {
    for (const k of this.keysOf(path)) {
      const body = this.entries.get(k)!.body;
      const list = Array.isArray(body) ? (body as unknown[]) : isItem(body) ? body[field] : null;
      if (!Array.isArray(list)) continue;
      const at = list.findIndex((v) => isItem(v) && v.id === item.id);
      const held = holds(new URLSearchParams(k.split("?")[1] ?? ""), item);
      if (held && at < 0) list.unshift(item);
      else if (held) list[at] = item;
      else if (at >= 0) list.splice(at, 1);
    }
  }
}

/** Whether a list asked with these filters holds an item. */
export function holds(filters: URLSearchParams, item: Item): boolean {
  for (const [name, wanted] of filters) {
    const yes = wanted === "true";
    const ok =
      name === "status"
        ? wanted.split(",").includes(String(item.status))
        : name === "review"
          ? (item.needs_review ?? false) === yes
          : name === "archived"
            ? (typeof item.archived_at === "string") === yes
            : name === "trash"
              ? (typeof item.deleted_at === "string") === yes
              : name === "favorites"
                ? !yes || item.favorite === true
                : name === "due_after"
                  ? typeof item.due_at === "string" && Date.parse(item.due_at) >= Date.parse(wanted)
                  : name === "due_before"
                    ? typeof item.due_at === "string" && Date.parse(item.due_at) < Date.parse(wanted)
                    : name === "kind" || name === "workspace_id"
                      ? item[name] === wanted
                      : name === "folder_id"
                        ? ("parent_id" in item ? item.parent_id : item.folder_id) === wanted
                        : true;
    if (!ok) return false;
  }
  return true;
}
