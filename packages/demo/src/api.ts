// The demo's API: the recorded answers of a real demo instance, and writes kept in memory until
// the page is reloaded (ADR-0047). Reads answer from the recording; a write changes the
// recorded resource and the lists that hold it, so the screens show it; a request someone sends
// in the chat replays a recorded run when its text matches one, and otherwise says it is a demo.

import { daysSince, shiftDates } from "./dates";
import type { DemoAccount, DemoEvent, RecordedRun } from "./types";

const JSON_TYPE = "application/json";
const RUNS = "/api/v1/runs";
const STREAM = /^\/api\/v1\/runs\/([^/]+)\/events\/stream$/;
const DAY_MS = 86_400_000;
const DATED = /^\d{4}-\d{2}-\d{2}(T\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[+-]\d{2}:?\d{2})?)?$/;

/** The time a query value names, when it is a date or an instant. */
function instant(v: string): number | null {
  if (!DATED.test(v)) return null;
  const t = Date.parse(v.length === 10 ? `${v}T00:00:00Z` : v);
  return Number.isNaN(t) ? null : t;
}

/** A recorded key with the dates of its query moved like those of its answer. */
function shiftKey(k: string, days: number): string {
  const at = k.indexOf("?");
  if (days === 0 || at < 0) return k;
  const [method, path] = k.slice(0, at).split(" ");
  const url = new URL(`http://demo${path}${k.slice(at)}`);
  for (const [n, v] of [...url.searchParams.entries()])
    url.searchParams.set(n, shiftDates(v, days) as string);
  return key(method!, url);
}

interface Entry {
  status: number;
  type: string;
  /** Parsed JSON, or text for anything else. */
  body: unknown;
}

type Item = Record<string, unknown>;

/** The key of a request: method, path and query parameters in order. */
export function key(method: string, url: URL): string {
  const params = [...url.searchParams.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  const query = params.length > 0 ? `?${new URLSearchParams(params).toString()}` : "";
  return `${method.toUpperCase()} ${url.pathname}${query}`;
}

function isItem(v: unknown): v is Item {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

/** The array a list answer holds: the answer itself, or its `items`. */
function listOf(body: unknown): unknown[] | null {
  if (Array.isArray(body)) return body;
  if (isItem(body) && Array.isArray(body.items)) return body.items;
  return null;
}

function json(status: number, body: unknown): Response {
  if (status === 204 || body === undefined) return new Response(null, { status });
  return new Response(JSON.stringify(body), { status, headers: { "content-type": JSON_TYPE } });
}

function problem(status: number, title: string, code: string): Response {
  return new Response(JSON.stringify({ title, status, code }), {
    status,
    headers: { "content-type": "application/problem+json" },
  });
}

function parse(text: string | null): unknown {
  if (!text) return {};
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return {};
  }
}

function sse(events: { type: string; payload: unknown }[], at: string): string {
  return events
    .map((e, i) => {
      const data = { seq: i + 1, type: e.type, payload: e.payload, created_at: at, step_id: null };
      return `id: ${i + 1}\nevent: ${e.type}\ndata: ${JSON.stringify(data)}\n\n`;
    })
    .join("");
}

export interface DemoOptions {
  /** The demo's own answer to a request it has no recording of, in the page's language. */
  unknownReply: () => string;
  now?: number;
  uuid?: () => string;
}

export class DemoApi {
  private readonly entries = new Map<string, Entry>();
  private readonly streams = new Map<string, string>();
  private readonly listeners = new Set<(e: DemoEvent) => void>();
  private signedIn = true;
  private readonly now: () => number;
  private readonly uuid: () => string;

  constructor(
    account: DemoAccount,
    private readonly runs: RecordedRun[],
    recordedAt: string,
    private readonly options: DemoOptions,
  ) {
    const days = daysSince(recordedAt, options.now ?? Date.now());
    this.now = () => options.now ?? Date.now();
    this.uuid = options.uuid ?? (() => crypto.randomUUID());
    for (const [k, r] of Object.entries(account.responses)) {
      const isJson = r.type.endsWith("json");
      const body = isJson ? shiftDates(parse(r.body), days) : r.body;
      this.entries.set(shiftKey(k, days), { status: r.status, type: r.type, body });
    }
    for (const run of runs) {
      const created = parse(run.created) as { run?: { id?: string } };
      if (created.run?.id) this.streams.set(created.run.id, run.events);
    }
  }

  on(listener: (e: DemoEvent) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  private emit(e: DemoEvent) {
    for (const l of this.listeners) l(e);
  }

  /** Answers one request to the API. */
  handle(method: string, url: URL, body: string | null): Response {
    const m = method.toUpperCase();
    const path = url.pathname;
    if (path === "/healthz" || path === "/readyz") return new Response("ok", { status: 200 });
    if (m === "GET" || m === "HEAD") return this.read(url);
    const input = parse(body);
    if (m === "POST" && path === "/api/v1/auth/logout") {
      this.signedIn = false;
      return json(204, undefined);
    }
    if (m === "POST" && path.startsWith("/api/v1/auth/login")) {
      this.signedIn = true;
      return json(200, { status: "authenticated" });
    }
    if (m === "POST" && path === RUNS) return this.startRun(input);
    if (m === "DELETE") return this.remove(path);
    if (m === "PATCH" || m === "PUT") return this.change(path, input);
    if (m === "POST") return this.create(path, input);
    return problem(405, "Not part of the demo.", "demo");
  }

  private read(url: URL): Response {
    const path = url.pathname;
    if (!this.signedIn && path === "/api/v1/me") return problem(401, "Signed out.", "unauthenticated");
    const stream = this.stream(url);
    if (stream !== null) {
      return new Response(stream, { status: 200, headers: { "content-type": "text/event-stream" } });
    }
    const entry = this.entries.get(key("GET", url)) ?? this.entries.get(`GET ${path}`) ?? this.nearest(url);
    if (!entry) {
      // Said where the demo's own tests look (apps/web/demo-e2e): a screen that reads something the
      // recording lacks shows an error to every visitor.
      console.warn(`[demo] not recorded: ${key("GET", url)}`);
      return problem(404, "Not part of the demo.", "demo");
    }
    if (typeof entry.body === "string") {
      return new Response(entry.body, { status: entry.status, headers: { "content-type": entry.type } });
    }
    return new Response(JSON.stringify(entry.body), {
      status: entry.status,
      headers: { "content-type": entry.type },
    });
  }

  /**
   * A read with dates in its query (a day or a week of the calendar, tasks due after a time) that
   * was recorded for other dates: another time zone moves midnight, and another week was never
   * opened. The recording of the same question closest in time answers; one more than two days
   * away answers its list empty, which is what an unrecorded week of a demo holds.
   */
  private nearest(url: URL): Entry | undefined {
    const asked = [...url.searchParams.entries()];
    const dated = asked.filter(([, v]) => instant(v) !== null);
    if (dated.length === 0) return undefined;
    let best: { entry: Entry; distance: number } | undefined;
    for (const k of this.keysOf(url.pathname)) {
      const params = new URLSearchParams(k.split("?")[1] ?? "");
      const same =
        [...params.keys()].length === asked.length &&
        asked.every(([n, v]) => params.has(n) && (instant(v) !== null || params.get(n) === v));
      if (!same) continue;
      const distance = Math.max(
        ...dated.map(([n, v]) => Math.abs(instant(v)! - (instant(params.get(n) ?? "") ?? Infinity))),
      );
      const entry = this.entries.get(k)!;
      if (!best || distance < best.distance) best = { entry, distance };
    }
    if (!best || best.distance <= 2 * DAY_MS) return best?.entry;
    const list = listOf(best.entry.body);
    if (list === null) return undefined;
    return {
      ...best.entry,
      body: Array.isArray(best.entry.body) ? [] : { ...(best.entry.body as Item), items: [] },
    };
  }

  /** The event stream of a run, or `null` when the URL is not one. */
  stream(url: URL): string | null {
    const id = STREAM.exec(url.pathname)?.[1];
    if (!id) return null;
    return (
      this.streams.get(id) ?? (this.entries.get(`GET ${url.pathname}`)?.body as string | undefined) ?? null
    );
  }

  /** Every recorded answer for this path, whatever its query. */
  private keysOf(path: string): string[] {
    return [...this.entries.keys()].filter((k) => k === `GET ${path}` || k.startsWith(`GET ${path}?`));
  }

  private parent(path: string): { list: string; id: string } | null {
    const at = path.lastIndexOf("/");
    if (at <= 0) return null;
    return { list: path.slice(0, at), id: decodeURIComponent(path.slice(at + 1)) };
  }

  private create(path: string, input: unknown): Response {
    const lists = this.keysOf(path).filter((k) => listOf(this.entries.get(k)?.body) !== null);
    if (lists.length === 0) {
      // An action on a resource (`/tasks/{id}/complete`...): the demo accepts it.
      return json(200, {});
    }
    const at = new Date(this.now()).toISOString();
    const item: Item = { id: this.uuid(), created_at: at, updated_at: at, ...(isItem(input) ? input : {}) };
    for (const k of lists) listOf(this.entries.get(k)?.body)?.unshift(item);
    this.entries.set(`GET ${path}/${String(item.id)}`, { status: 200, type: JSON_TYPE, body: item });
    return json(201, item);
  }

  private change(path: string, input: unknown): Response {
    const patch = isItem(input) ? input : {};
    if (path === "/api/v1/me" && typeof patch.locale === "string") {
      this.emit({ kind: "locale", locale: patch.locale });
    }
    let result: unknown = patch;
    const own = this.entries.get(`GET ${path}`);
    if (own && isItem(own.body)) {
      // `/me` answers the person in `user`, next to their agent and spaces: what they change is theirs.
      own.body =
        path === "/api/v1/me" && isItem(own.body.user)
          ? { ...own.body, user: { ...own.body.user, ...patch } }
          : { ...own.body, ...patch };
      result = own.body;
    }
    const parent = this.parent(path);
    if (parent) {
      for (const k of this.keysOf(parent.list)) {
        const list = listOf(this.entries.get(k)?.body);
        list?.forEach((v, i) => {
          if (isItem(v) && String(v.id) === parent.id) {
            list[i] = { ...v, ...patch };
            if (result === patch) result = list[i];
          }
        });
      }
    }
    return json(200, result);
  }

  private remove(path: string): Response {
    this.entries.delete(`GET ${path}`);
    const parent = this.parent(path);
    if (parent) {
      for (const k of this.keysOf(parent.list)) {
        const list = listOf(this.entries.get(k)?.body);
        if (!list) continue;
        const at = list.findIndex((v) => isItem(v) && String(v.id) === parent.id);
        if (at >= 0) list.splice(at, 1);
      }
    }
    return json(204, undefined);
  }

  private startRun(input: unknown): Response {
    const text = isItem(input) && typeof input.text === "string" ? input.text.trim() : "";
    const same = (a: string) => a.trim().toLowerCase() === text.toLowerCase();
    const recorded = this.runs.find((r) => same(r.request));
    if (recorded)
      return new Response(recorded.created, { status: 201, headers: { "content-type": JSON_TYPE } });

    const at = new Date(this.now()).toISOString();
    const template = this.runs[0] ? (parse(this.runs[0].created) as { run?: Item; message?: Item }) : {};
    const id = this.uuid();
    const created = {
      run: { ...template.run, id, status: "queued", created_at: at, updated_at: at },
      message: { ...template.message, id: this.uuid(), role: "user", content: text, created_at: at },
    };
    this.streams.set(
      id,
      sse(
        [
          { type: "run.status", payload: { status: "running" } },
          { type: "message.created", payload: { role: "assistant", content: this.options.unknownReply() } },
          { type: "run.status", payload: { status: "succeeded" } },
        ],
        at,
      ),
    );
    return json(201, created);
  }
}
