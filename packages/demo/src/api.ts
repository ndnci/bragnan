// The demo's API: the recorded answers of a real demo instance, and writes kept in memory until
// the page is reloaded (ADR-0047). Reads answer from the recording; a write changes the
// recorded resource and the lists that hold it, so the screens show it, and answers what the API
// promises (contract.ts). A write the demo cannot show is refused, and the page says why. A request
// someone sends in the chat replays a recorded run when its text matches one, and otherwise says
// it is a demo.

import pageTiles from "../../../contracts/page-tiles.json";
import { around } from "./around";
import { HOME_ASSISTANT } from "./home";
import { DemoHomes } from "./homes";
import { DemoKept } from "./kept";
import { DemoBoard } from "./board";
import { Contract, isItem, type ApiDocument, type Item, type Operation } from "./contract";
import { daysSince, shiftDates } from "./dates";
import { EFFECTS, REFUSED, saveText } from "./effects";
import { blocks } from "./play";
import { graphOf, helpersOf } from "./graph";
import { holds, State, type Entry } from "./state";
import { DemoLife } from "./life";
import { DemoPages, Refused } from "./pages";
import { DemoSpaces } from "./spaces";
import type { StartTexts } from "./starts";
import { DemoTables, NOT_HERE } from "./tables";
import type { DemoAccount, DemoEvent, RecordedRun } from "./types";

const JSON_TYPE = "application/json";
const RUNS = "/api/v1/runs";
const ACTIVITY = "/api/v1/activity/runs";
/** Where files are used: nothing of the demo names one of its files. */
const FILE_USES = /^\/api\/v1\/files\/[^/]+\/uses$/;
const SOURCES = /^\/api\/v1\/runs\/[^/]+\/sources$/;
const HELPERS = /^\/api\/v1\/runs\/([^/]+)\/helpers$/;
const BOARD = `${RUNS}/board`;
const FILES = "/api/v1/files";
const TABLES = "/api/v1/tables";
const PAGES = "/api/v1/pages";
const VALUES = "/api/v1/values";
const HOMES = "/api/v1/homes";
const PUBLIC_PAGES = "/api/v1/me/public-pages";
const PAGE_DOMAINS = "/api/v1/me/page-domains";
const VISIT = "/api/v1/shared/page";
/** Every topic, and the two ways to find a request (ADR-0119). */
const TOPICS = `${RUNS}/topics`;
const SEARCH = `${RUNS}/search`;
const RECENT = `${RUNS}/recent`;
/** What nobody reads on screen, which a search does not look at: identifiers, checksums, times, types of files. */
const UNREAD =
  /^([0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}|[0-9a-f]{32,}|\d{4}-\d\d-\d\dT[\d:.]+(Z|[+-]\d\d:?\d\d)|(text|image|audio|video|font|application)\/[\w.+-]+)$/i;
const FIND = `${RUNS}/find`;
/** Which arrangement of the home screen suits what is described (ADR-0156). */
const SUGGEST = "/api/v1/me/layouts/suggest";
/** What one of two people says, to be said in the language of the other (ADR-0201). */
const INTERPRET = "/api/v1/voice/interpret";
/** `GET` and `POST` about one request of the board, and the removal of a card. */
const TOPIC = /^\/api\/v1\/runs\/([^/]+)\/topic$/;
const VERSION = /^\/api\/v1\/runs\/([^/]+)\/version$/;
const COMPARE = /^\/api\/v1\/runs\/([^/]+)\/compare$/;
const RETRY = /^\/api\/v1\/runs\/([^/]+)\/retry$/;
const SEEN = /^\/api\/v1\/runs\/([^/]+)\/seen$/;
const CANCEL = /^\/api\/v1\/runs\/([^/]+)\/cancel$/;
const CARD = /^\/api\/v1\/runs\/board\/([^/]+)$/;
const REQUEST = /^\/api\/v1\/runs\/([^/]+)$/;
/** Milliseconds between two events of a request followed from its card alone. */
const PACE = 450;
const HOUR_MS = 3_600_000;
const STREAM = /^\/api\/v1\/runs\/([^/]+)\/events\/stream$/;
const DAY_MS = 86_400_000;
const DATED = /^\d{4}-\d{2}-\d{2}(T\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[+-]\d{2}:?\d{2})?)?$/;

/** What a query says of how a list is shown, not of what is in it. */
const PRESENTED = new Set(["sort", "order", "ascending", "limit", "offset", "depth"]);
/** What asks for the rest of a list: the recording holds all of it. */
const FURTHER = ["before", "after", "cursor"];
/** Those that share the most words with what is described, three at most: a word few of them have counts for more. */
export function closest<T extends { text: string }>(question: string, all: readonly T[]): T[] {
  const wordsOf = (text: string) =>
    new Set(text.toLowerCase().match(/[\p{L}\p{M}]{4,}|[\p{sc=Han}\p{sc=Hiragana}\p{sc=Katakana}]/gu) ?? []);
  const read = all.map((one) => ({ one, words: wordsOf(one.text) }));
  const asked = [...wordsOf(question)].map((word) => ({
    word,
    weight: 1 / read.filter(({ words }) => words.has(word)).length ** 2,
  }));
  return read
    .map(({ one, words }) => ({
      one,
      common: asked.reduce((sum, { word, weight }) => (words.has(word) ? sum + weight : sum), 0),
    }))
    .filter((a) => a.common > 0)
    .sort((a, b) => b.common - a.common)
    .slice(0, 3)
    .map((a) => a.one);
}

/** The field of an item a filter looks at: a folder is in its parent. */
const FIELD = (filter: string, item: Item) =>
  filter === "folder_id" && "parent_id" in item ? "parent_id" : filter;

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

/** Files and folders are in the order of their names, which are not the same in every language. */
function sortByName(list: unknown) {
  if (!Array.isArray(list)) return;
  const name = (v: unknown) => (isItem(v) ? String(v.name).toLowerCase() : "");
  list.sort((a, b) => name(a).localeCompare(name(b)));
}

/** The closest day first, as the server does, and what has no day after. */
function sortByDue(list: unknown) {
  if (!Array.isArray(list)) return;
  const due = (v: unknown) => (isItem(v) && typeof v.due_at === "string" ? Date.parse(v.due_at) : Infinity);
  list.sort((a, b) => (due(a) === due(b) ? 0 : due(a) - due(b)));
}

/** The key of a request: method, path and query parameters in order. */
export function key(method: string, url: URL): string {
  const params = [...url.searchParams.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  const query = params.length > 0 ? `?${new URLSearchParams(params).toString()}` : "";
  return `${method.toUpperCase()} ${url.pathname}${query}`;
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

/** A field the server would refuse. */
function refused({ field, code }: Refused): Response {
  const status = code === "changed" ? 409 : 422;
  return new Response(
    JSON.stringify({ title: "Not accepted.", status, code: "validation", fields: [{ field, code }] }),
    { status, headers: { "content-type": "application/problem+json" } },
  );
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
  /** The API's OpenAPI document: the demo answers what it promises. */
  contract: ApiDocument;
  /** The demo's own answer to a request it has no recording of, in the page's language. */
  unknownReply: () => string;
  /** The arrangements of the home screen and their texts, in the page's language: what the demo suggests from. */
  arrangements?: (screen: "wide" | "phone") => { id: string; text: string }[];
  /** The screens of the app with their names and texts, in the page's language: what a search in all of it finds. */
  places?: () => { to: string; title: string; about: string; text: string }[];
  /** The recorded request that a text stands for (its translation, say), if any. */
  recordedRequest?: (text: string) => string | undefined;
  /** A recorded text in the page's language; a text the demo does not know stays as it is. */
  shown?: (text: string) => string;
  /** What the pages to begin with say (crates/pages/messages), in the page's language. English without it. */
  starts?: () => StartTexts;
  /** The recorded requests have their cards when the page opens, the first two still at work. */
  cards?: boolean;
  /**
   * A list that was never recorded is an empty one, for an app that reads other things than the page
   * that was recorded. Without it, the read is refused, which the page's own tests look for.
   */
  emptyLists?: boolean;
  /** What an owner and a member may do, for a recording made before people had roles (ADR-0096). */
  roles?: { owner: readonly string[]; member: readonly string[] };
  /** The address of the one page of somebody that the demo opens as a visitor sees it. */
  visited?: string;
  now?: number;
  uuid?: () => string;
}

export class DemoApi {
  private readonly contract: Contract;
  private readonly state: State;
  private readonly entries: Map<string, Entry>;
  private readonly streams = new Map<string, string>();
  /** The last request sent here: the next message may go on with its conversation. */
  private lastRun: string | null = null;
  private readonly listeners = new Set<(e: DemoEvent) => void>();
  private readonly board: DemoBoard;
  private readonly tables: DemoTables;
  private readonly pages: DemoPages;
  private readonly life: DemoLife;
  private readonly homes: DemoHomes;
  private readonly kept: DemoKept;
  private readonly spaces: DemoSpaces;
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
    const passed = ((options.now ?? Date.now()) - Date.parse(recordedAt)) / 86_400_000;
    this.now = () => options.now ?? Date.now();
    this.uuid = options.uuid ?? (() => crypto.randomUUID());
    this.contract = new Contract(options.contract);
    const shown = options.shown ?? ((text: string) => text);
    this.state = new State(this.contract, () => new Date(this.now()).toISOString(), this.uuid, shown);
    this.entries = this.state.entries;
    for (const [k, r] of Object.entries(account.responses)) {
      const isJson = r.type.endsWith("json");
      const body = isJson ? shiftDates(parse(r.body), days, passed) : r.body;
      this.entries.set(shiftKey(k, days), { status: r.status, type: r.type, body });
    }
    const me = this.state.object("/api/v1/me");
    if (me && !me.role && options.roles) {
      const key = isItem(me.user) && me.user.is_instance_admin === true ? "owner" : "member";
      me.role = this.state.make("MyRole", { key, capabilities: [...options.roles[key]] });
    }
    // What the API gained since the recording, once the above has seen what it lacked.
    for (const [k, entry] of this.entries) {
      const promised = this.contract.find("GET", k.split(" ")[1]?.split("?")[0] ?? "")?.answer;
      if (promised && entry.status < 300) entry.body = this.contract.completed(promised, entry.body);
    }
    for (const run of runs) {
      const created = parse(run.created) as { run?: Item };
      if (typeof created.run?.id !== "string") continue;
      this.streams.set(created.run.id, run.events);
      // Opened by its address after a reload, it says what was asked, like a real one.
      this.keep({ ...created.run, question: run.request });
    }
    this.board = new DemoBoard(this.now, (at) => new Date(at).toISOString());
    this.tables = new DemoTables(this.state);
    this.pages = new DemoPages(
      this.state,
      options.visited ?? "https://bragnan.example.test/page/demo",
      (source) => this.counted(source),
      (path, input) =>
        this.tables.answer("POST", new URL(`https://demo.example.test/api/v1/tables${path}`), input),
      options.starts,
      () => this.kept.first(),
    );
    this.life = new DemoLife(this.state);
    this.homes = new DemoHomes(this.state, this.now);
    this.kept = new DemoKept(
      this.now,
      () => this.state.uuid(),
      () => String(this.state.object("/api/v1/budgets")?.currency ?? "EUR"),
    );
    this.spaces = new DemoSpaces(this.state);
    if (options.cards) {
      this.deal();
      this.life.fill();
      this.pages.fill(this.tables.fill());
      this.home();
      this.spaces.fill();
    }
  }

  /** The homes, in the menu from the start: on a server, they wait out of it until each person shows them. */
  private home() {
    const me = this.state.object("/api/v1/me");
    if (!me || !isItem(me.user) || !isItem(me.user.preferences)) return;
    const { preferences } = me.user;
    const words = (v: unknown) => (Array.isArray(v) ? v.filter((w) => typeof w === "string") : []);
    me.features = [...new Set([...words(me.features), "home"])];
    preferences.hidden_features = words(preferences.hidden_features).filter((f) => f !== "home");
    this.homes.fill(this.pages.values.connect(HOME_ASSISTANT), String(me.user.display_name));
  }

  /** Cards to look at from the start: two requests at work side by side, the others over. */
  private deal() {
    const at = this.now();
    // The oldest first, as they were asked: each one follows the last of its topic.
    for (const [i, recorded] of [...this.runs.entries()].reverse()) {
      const { run } = parse(recorded.created) as { run?: Item };
      if (!run) continue;
      const how =
        i < 2
          ? { startedAt: at - i * 1_000, pace: i === 0 ? 1_400 : 2_400 }
          : { startedAt: at - i * HOUR_MS, pace: PACE, seen: i > 2 };
      this.board.add(run, recorded.request, recorded.events, how);
    }
  }

  /** The cards of the requests as they are now. */
  cards(): unknown {
    return this.inWords(this.board.cards());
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
    const input = parse(body);
    if (path === TABLES || path.startsWith(`${TABLES}/`))
      return this.table(m, url, isItem(input) ? input : {});
    if (m === "POST" && path === VISIT) return this.visit(isItem(input) ? input : {});
    if (path === PAGES || path.startsWith(`${PAGES}/`)) return this.page(m, url, isItem(input) ? input : {});
    if (this.spaces.has(m, path)) return this.thread(m, url, isItem(input) ? input : {});
    if (this.kept.has(m, path)) return this.written(m, url, isItem(input) ? input : {});
    if (path === HOMES || path.startsWith(`${HOMES}/`))
      return this.devices(m, url, isItem(input) ? input : {});
    if (path === VALUES || path.startsWith(`${VALUES}/`))
      return this.value(m, url, isItem(input) ? input : {});
    if (m === "GET" || m === "HEAD") return this.read(url);
    if (m === "POST" && path === "/api/v1/auth/logout") {
      this.signedIn = false;
      return json(204, undefined);
    }
    if (m === "POST" && path.startsWith("/api/v1/auth/login")) {
      this.signedIn = true;
      return json(200, { status: "authenticated" });
    }
    if (m === "POST" && path === RUNS) return this.startRun(input);
    if (m === "POST" && path === FIND) return this.find(input);
    if (m === "POST" && path === SUGGEST) return this.suggest(input);
    // No model works here: it says so, as for any request of one's own.
    if (m === "POST" && path === INTERPRET) {
      const said = isItem(input) && typeof input.text === "string" ? input.text : "";
      return json(201, this.answered(said, this.options.unknownReply()));
    }
    if (m === "POST" && path === `${FILES}/upload`) return this.save(url, body);
    const seen = m === "POST" && SEEN.exec(path)?.[1];
    if (seen) {
      this.board.seen(seen);
      return json(204, undefined);
    }
    const compared = m === "POST" && COMPARE.exec(path)?.[1];
    if (compared) return this.compare(compared, input);
    const again = method === "POST" && isItem(input) && input.anew === true && RETRY.exec(path)?.[1];
    if (again) return this.anew(again);
    const version = m === "POST" && VERSION.exec(path)?.[1];
    if (version && !this.board.has(version)) return this.refuse("POST /api/v1/runs/{id}/version");
    if (version)
      return this.board.choose(version)
        ? json(204, undefined)
        : problem(404, "This message has one version.", "not_found");
    const away = m === "DELETE" && CARD.exec(path)?.[1];
    if (away) {
      this.board.putAway(away);
      return json(204, undefined);
    }
    const erased = m === "DELETE" && REQUEST.exec(path)?.[1];
    if (erased && this.board.has(erased)) {
      if (!this.board.erase(erased)) return problem(409, "It is still at work.", "conflict");
      this.state.drop(erased, "id");
      this.entries.delete(`GET ${path}`);
      return json(204, undefined);
    }
    const stopped = m === "POST" && CANCEL.exec(path)?.[1];
    if (stopped) this.board.stop(stopped);
    return this.write(m, path, isItem(input) ? input : {});
  }

  private table(method: string, url: URL, input: Item): Response {
    const op = this.contract.find(method, url.pathname);
    const answer = this.tables.answer(method, url, input);
    if (answer === NOT_HERE) return this.refuse(op?.name ?? `${method} ${url.pathname}`);
    if (answer === undefined || !op) return problem(404, "No such table.", "not_found");
    return json(op.status, op.answer ? this.inWords(answer) : undefined);
  }

  private page(method: string, url: URL, input: Item): Response {
    const op = this.contract.find(method, url.pathname);
    const answer = this.pages.answer(method, url, input);
    if (answer instanceof Refused) return refused(answer);
    if (answer === undefined || !op) return problem(404, "No such page.", "not_found");
    return json(op.status, op.answer ? this.inWords(answer) : undefined);
  }

  /** The conversations of the shared space (ADR-0271). */
  private thread(method: string, url: URL, input: Item): Response {
    const op = this.contract.find(method, url.pathname);
    const answer = this.spaces.answer(method, url, input);
    if (answer instanceof Refused) return refused(answer);
    if (!answer || !op) return problem(404, "No such conversation.", "not_found");
    return json(op.status, op.answer ? this.inWords(answer) : undefined);
  }

  /** Something that changes when one of these conversations does. */
  said(): string {
    return this.spaces.signature();
  }

  /** The texts kept up to date on a page (ADR-0307). */
  private written(method: string, url: URL, input: Item): Response {
    const op = this.contract.find(method, url.pathname);
    const answer = this.kept.answer(method, url.pathname, input);
    return answer === undefined || !op
      ? problem(404, "No such text.", "not_found")
      : json(op.status, this.inWords(answer));
  }

  /** Something that changes when one of them has been written. */
  wrote(): string {
    return this.kept.signature();
  }

  /** The fictional homes: their lights, their shutters, and who opens them (ADR-0309). */
  private devices(method: string, url: URL, input: Item): Response {
    const op = this.contract.find(method, url.pathname);
    const answer = this.homes.answer(method, url, input);
    if (answer instanceof Refused) return refused(answer);
    if (answer === undefined || !op) return problem(404, "No such home.", "not_found");
    return json(op.status, op.answer ? this.inWords(answer) : undefined);
  }

  /** Data that the widgets of pages share (ADR-0285). */
  private value(method: string, url: URL, input: Item): Response {
    const op = this.contract.find(method, url.pathname);
    const answer = this.pages.values.answer(method, url, input);
    if (answer instanceof Refused) return refused(answer);
    if (answer === undefined || !op) return problem(404, "No such data.", "not_found");
    return json(op.status, op.answer ? this.inWords(answer) : undefined);
  }

  /** What the rows of a table come to: how many there are, or what a column adds up to. */
  private counted(source: Item): number | null {
    const at = new URL(`https://demo.example.test${TABLES}/${String(source.table_id)}/summary`);
    const { field, measure } = source;
    const told = this.tables.answer("POST", at, {
      measures: typeof field === "string" ? [{ field, measure: measure ?? "sum" }] : [],
    });
    const total = isItem(told) && isItem(told.total) ? told.total : null;
    if (!total) return null;
    const n = typeof field === "string" ? (total.measures as unknown[] | undefined)?.[0] : total.count;
    return typeof n === "number" ? n : null;
  }

  /** The page of somebody, as anyone sees it (ADR-0270). */
  private visit(input: Item): Response {
    const seen = input.slug === "demo" && this.pages.visited((id, chart) => this.copyOf(id, chart));
    return seen
      ? json(200, this.inWords(seen))
      : problem(404, "There is nothing at this address.", "not_found");
  }

  /** A table as visitors have it: its first columns and rows, or what a chart counts of it. */
  private copyOf(id: string, chart?: Item): unknown {
    const at = new URL(`https://demo.example.test${TABLES}/${id}`);
    const table = this.tables.answer("GET", at, {});
    if (chart && isItem(table) && Array.isArray(table.fields)) {
      const { group_by, split_by, against, period, measure } = chart;
      const up = isItem(measure) ? measure.field : undefined;
      const summary = this.tables.answer("POST", new URL(`${at.href}/summary`), {
        group_by,
        split_by,
        period,
        measures: measure ? [measure] : [],
        points: chart.chart === "scatter" ? [against, up] : undefined,
      });
      const shown = [group_by, split_by, against, up];
      const fields = (table.fields as Item[]).filter((f) => shown.includes(f.key));
      return {
        name: table.name,
        fields,
        chart: { chart: chart.chart, group_by, split_by, against, period, measure },
        summary,
      };
    }
    const found = this.tables.answer("POST", new URL(`${at.href}/rows/find`), {
      limit: pageTiles.table.rows,
    });
    if (!isItem(table) || !isItem(found) || !Array.isArray(table.fields) || !Array.isArray(found.rows))
      return;
    return {
      name: table.name,
      fields: table.fields.slice(0, pageTiles.table.columns),
      rows: (found.rows as Item[]).map((r) => r.cells),
      total: found.total,
      labels: found.labels,
    };
  }

  private read(url: URL): Response {
    const path = url.pathname;
    if (!this.signedIn && path === "/api/v1/me") return problem(401, "Signed out.", "unauthenticated");
    if (path === BOARD) return json(200, this.cards());
    if (path === PUBLIC_PAGES) return json(200, this.inWords(this.pages.published()));
    if (path === PAGE_DOMAINS) return json(200, this.pages.domains());
    if (FILE_USES.test(path)) return json(200, { conversations: 0, rows: 0, robots: 0, places: [] });
    const shown = this.options.shown ?? ((text: string) => text);
    if (path === TOPICS) {
      const used = (run: string) => {
        const said = this.state.named(run).find((r) => typeof r.tokens === "number");
        return { tokens: Number(said?.tokens ?? 0), cost_micros: Number(said?.cost_micros ?? 0) };
      };
      return json(200, this.inWords(this.board.topics(url.searchParams, shown, used)));
    }
    // Those of the board, which can be opened: the recording's own list names others.
    if (path === RECENT && this.options.cards) {
      const { searchParams: asked } = url;
      const recent = this.board.recent(asked.get("q"), Number(asked.get("limit") ?? 20), shown);
      return json(200, this.inWords(recent));
    }
    if (path === SEARCH) {
      // One page has them all.
      const found = url.searchParams.has("before") ? [] : this.board.search(url.searchParams.get("q"), shown);
      return json(200, this.inWords(found));
    }
    const widget = this.life.answer(url) ?? around(url, this.state, this.now());
    if (widget !== undefined) return json(200, this.inWords(widget));
    const compared = COMPARE.exec(path)?.[1];
    if (compared) return json(200, this.compared(compared));
    const topic = TOPIC.exec(path)?.[1];
    if (topic) {
      const found = this.board.topic(topic);
      return found ? json(200, this.inWords(found)) : problem(404, "No such request.", "not_found");
    }
    const stream = this.stream(url);
    if (stream !== null) {
      return new Response(stream, { status: 200, headers: { "content-type": "text/event-stream" } });
    }
    const entry =
      this.entries.get(key("GET", url)) ??
      this.searched(url) ??
      this.entries.get(`GET ${path}`) ??
      this.nearest(url) ??
      this.alike(url) ??
      this.helped(path) ??
      this.derived(path) ??
      this.empty(path);
    if (!entry) {
      // Said where the demo's own tests look (apps/web/demo-e2e): a screen that reads something the
      // recording lacks shows an error to every visitor.
      console.warn(`[demo] not recorded: ${key("GET", url)}`);
      return problem(404, "Not part of the demo.", "demo");
    }
    if (typeof entry.body === "string") {
      return new Response(shown(entry.body), {
        status: entry.status,
        headers: { "content-type": entry.type },
      });
    }
    const body = this.inWords(entry.body);
    if (path === FILES && isItem(body)) for (const list of [body.folders, body.files]) sortByName(list);
    if (path === "/api/v1/tasks" && url.searchParams.get("sort") === "due") sortByDue(body);
    return new Response(JSON.stringify(body), {
      status: entry.status,
      headers: { "content-type": entry.type },
    });
  }

  /** A search (`?q=`) nobody typed while recording: what the recorded list holds with every word asked. */
  private searched(url: URL): Entry | undefined {
    const words = (url.searchParams.get("q") ?? "").toLowerCase().split(/\s+/).filter(Boolean);
    if (words.length === 0) return undefined;
    // By the words on screen, in the page's language.
    const unasked = new URL(url);
    unasked.searchParams.delete("q");
    const size = (e: Entry | undefined) => JSON.stringify(e?.body ?? null).length;
    // The same list unsearched; failing that, the fullest recording of it, whatever its filters.
    const entry =
      this.everyFile(url.pathname) ??
      this.entries.get(key("GET", unasked)) ??
      [url.pathname, ...this.state.keysOf(url.pathname)]
        .map((k) => this.entries.get(k.startsWith("GET ") ? k : `GET ${k}`))
        .sort((a, b) => size(b) - size(a))[0];
    if (!entry || typeof entry.body !== "object" || entry.body === null) return undefined;
    const matching = (list: unknown[]) =>
      list.filter((v) => {
        if (!isItem(v)) return false;
        const said = Object.values(v)
          .flat()
          .filter((x): x is string => typeof x === "string" && !UNREAD.test(x));
        const all = said.map(this.state.shown).join(" ").toLowerCase();
        return words.every((w) => all.includes(w));
      });
    const body = Array.isArray(entry.body)
      ? matching(entry.body)
      : Object.fromEntries(
          Object.entries(entry.body).map(([k, v]) => [k, Array.isArray(v) ? matching(v) : v]),
        );
    return { ...entry, body };
  }

  /** A search looks in every folder, and not in the trash. */
  private everyFile(path: string): Entry | undefined {
    const root = path === FILES ? this.state.object(FILES) : null;
    if (!root) return undefined;
    const every = (what: "files" | "folders") => {
      const found = new Map<unknown, Item>();
      for (const k of this.state.keysOf(FILES)) {
        const body = this.entries.get(k)?.body;
        const listed = isItem(body) && Array.isArray(body[what]) ? (body[what] as unknown[]) : [];
        for (const f of listed) if (isItem(f) && typeof f.deleted_at !== "string") found.set(f.id, f);
      }
      return [...found.values()];
    };
    const body = { ...root, folder: null, path: [], folders: every("folders"), files: every("files") };
    return { status: 200, type: JSON_TYPE, body };
  }

  /**
   * A read with dates in its query (a day or a week of the calendar, tasks due after a time) that
   * was recorded for other dates: another time zone moves midnight, and another week was never
   * opened. The recording of the same question closest in time answers; one more than two days
   * away answers empty, which is what an unrecorded week of a demo holds.
   */
  private nearest(url: URL): Entry | undefined {
    const asked = [...url.searchParams.entries()];
    const dated = asked.filter(([, v]) => instant(v) !== null);
    if (dated.length === 0) return undefined;
    let best: { entry: Entry; distance: number } | undefined;
    for (const k of this.state.keysOf(url.pathname)) {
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
    const asking = this.contract.find("GET", url.pathname);
    return asking?.answer ? { ...best.entry, body: this.contract.blank(asking.answer) } : undefined;
  }

  /**
   * The same list asked another way (another order, a page of another size, fewer filters): the recording
   * that says no more than what is asked, with what the filters asked for keep of it.
   */
  private alike(url: URL): Entry | undefined {
    const asked = [...url.searchParams.entries()].filter(([n]) => !PRESENTED.has(n));
    let best: { entry: Entry; more: number; of: Set<string> } | undefined;
    for (const k of this.state.keysOf(url.pathname)) {
      const params = [...new URLSearchParams(k.split("?")[1] ?? "").entries()].filter(
        ([n]) => !PRESENTED.has(n),
      );
      const fits = params.every(([n, v]) => {
        const wanted = url.searchParams.get(n);
        // Only what was asked at these dates.
        if (wanted === null) return instant(v) === null;
        const held = v.split(",");
        return wanted.split(",").every((w) => held.includes(w));
      });
      if (!fits) continue;
      // `trash=true` is another list; `workspace_id=…` is the only one there is.
      const more = params
        .filter(([n]) => !url.searchParams.has(n))
        .reduce((sum, [, v]) => sum + (v === "true" ? 10 : 1), 0);
      // Of two that say as much more, the one about what was asked.
      if (!best || more < best.more || (more === best.more && params.length > best.of.size))
        best = { entry: this.entries.get(k)!, more, of: new Set(params.map(([n]) => n)) };
    }
    if (!best) return undefined;
    const { body } = best.entry;
    const lists = (Array.isArray(body) ? [body] : isItem(body) ? Object.values(body) : []).filter(
      (v): v is unknown[] => Array.isArray(v),
    );
    const further = FURTHER.some((n) => url.searchParams.has(n));
    const filters = asked.filter(([n]) => !FURTHER.includes(n));
    // Another question, which nothing here can answer.
    const known = (n: string) => lists.some((l) => l.some((v) => isItem(v) && FIELD(n, v) in v));
    if (!filters.every(([n]) => best.of.has(n) || known(n))) return undefined;
    const kept = (list: unknown[]) =>
      further
        ? []
        : list.filter(
            (v) => !isItem(v) || holds(new URLSearchParams(filters.filter(([n]) => FIELD(n, v) in v)), v),
          );
    if (Array.isArray(body)) return { ...best.entry, body: kept(body) };
    if (!isItem(body)) return best.entry;
    const fields = Object.entries(body).map(([k, v]) => [k, Array.isArray(v) ? kept(v) : v]);
    return { ...best.entry, body: Object.fromEntries(fields) };
  }

  /** A list nobody recorded, for an app that may ask for it (`emptyLists`). */
  private empty(path: string): Entry | undefined {
    const answer = this.options.emptyLists ? this.contract.find("GET", path)?.answer : undefined;
    const blank = answer ? this.contract.blank(answer) : undefined;
    return Array.isArray(blank) ? { status: 200, type: JSON_TYPE, body: blank } : undefined;
  }

  /**
   * A read about one recorded thing that nobody opened while recording (a task, the versions of a
   * memory): what the lists say of it. Only when they say all the API promises, but for lists of
   * more details, which are empty.
   */
  private derived(path: string): Entry | undefined {
    const asking = this.contract.find("GET", path);
    const [name, id] = Object.entries(asking?.params ?? {}).at(-1) ?? [];
    if (!asking?.answer || name === undefined || id === undefined) return undefined;
    const known = this.state.named(id, name);
    if (known.length === 0) return undefined;
    const blank = this.contract.blank(asking.answer);
    if (Array.isArray(blank)) return { status: 200, type: JSON_TYPE, body: blank };
    const { properties, required } = this.contract.fields(asking.answer);
    // `{ item, history, shares }`: the thing in a field of its own, or the thing itself.
    const inner = properties.item;
    const item = inner && known.find((v) => this.contract.problem(inner, v) === null);
    for (const found of item ? [{ item }] : known) {
      const said = this.contract.known(asking.answer, found);
      if (required.every((k) => k in said || Array.isArray((blank as Item)[k]))) {
        return { status: 200, type: JSON_TYPE, body: { ...(blank as Item), ...said } };
      }
    }
    return undefined;
  }

  /** The helpers of a request nobody opened while recording: Activity knows them. */
  private helped(path: string): Entry | undefined {
    // The recording may be older than the sources: a request that names none shows none.
    if (SOURCES.test(path)) return { status: 200, type: JSON_TYPE, body: [] };
    const id = HELPERS.exec(path)?.[1];
    if (id === undefined) return undefined;
    const activity = this.entries.get(`GET ${ACTIVITY}/${id}`)?.body;
    const blank = this.contract.blank(this.contract.schema("RequestHelper")) as Item;
    return { status: 200, type: JSON_TYPE, body: helpersOf(isItem(activity) ? activity : {}, blank) };
  }

  /** The event stream of a run, or `null` when the URL is not one. */
  stream(url: URL): string | null {
    const id = STREAM.exec(url.pathname)?.[1];
    if (!id) return null;
    const events =
      this.streams.get(id) ?? (this.entries.get(`GET ${url.pathname}`)?.body as string | undefined);
    return events === undefined ? null : this.translated(events);
  }

  /** How many events of the request a stream follows happened before it was opened. */
  happened(url: URL): number {
    return this.board.happened(STREAM.exec(url.pathname)?.[1] ?? "");
  }

  /**
   * A write: what it does here (effects.ts) or, failing that, what its contract says it changes.
   * The answer always has the shape the API promises, since the app keeps it as the server's.
   */
  private write(method: string, path: string, input: Item): Response {
    const op = this.contract.find(method, path);
    const effect = op && EFFECTS[op.name];
    const answer = !op
      ? REFUSED
      : effect
        ? effect(this.state, { params: op.params, input })
        : this.usual(op, path, input);
    if (!op || answer === REFUSED) return this.refuse(op?.name ?? `${method} ${path}`);
    if (path === "/api/v1/me" && typeof input.locale === "string") {
      this.emit({ kind: "locale", locale: input.locale });
    }
    return json(op.status, op.answer ? this.inWords(answer) : undefined);
  }

  /** A text changed in the editor is kept, as a new version. Another file is not: the demo stores none. */
  private save(url: URL, text: string | null): Response {
    // The editor alone says which version it started from.
    const file = url.searchParams.has("base") ? url.searchParams.get("replace") : null;
    const saved = file && text !== null ? saveText(this.state, file, text) : REFUSED;
    return saved === REFUSED ? this.refuse(`POST ${FILES}/upload`) : json(201, this.inWords(saved));
  }

  /** The page says it: a button that does nothing looks broken. */
  private refuse(what: string): Response {
    this.emit({ kind: "refused", what });
    return problem(403, "Not part of the demo.", "demo");
  }

  /** A write with nothing of its own to do: a removal, a change to a thing, or to a settings page. */
  private usual(op: Operation, path: string, input: Item): unknown {
    const [name, id] = Object.entries(op.params).at(-1) ?? [];
    const method = op.name.split(" ")[0];
    if (method === "POST") return REFUSED;
    if (method === "DELETE") {
      const dropped = id === undefined ? null : this.state.drop(id, name);
      if (!dropped) return REFUSED;
      this.entries.delete(`GET ${path}`);
      if (!op.answer) return undefined;
      return this.contract.problem(op.answer, dropped) === null ? dropped : this.contract.blank(op.answer);
    }
    const read = this.contract.readOf(op);
    const page = read === null ? null : this.state.object(read);
    if (page && op.answer) {
      const patch = this.contract.known(op.answer, input);
      if (Object.keys(patch).length === 0) return REFUSED;
      return Object.assign(page, patch);
    }
    if (id === undefined) return REFUSED;
    const patch = op.answer ? this.contract.known(op.answer, input) : input;
    if (Object.keys(patch).length === 0) return REFUSED;
    const changed = this.state.change(id, patch, name);
    const { answer } = op;
    if (!answer) return changed.length > 0 ? undefined : REFUSED;
    return changed.find((v) => this.contract.problem(answer, v) === null) ?? REFUSED;
  }

  private startRun(input: unknown): Response {
    const text = isItem(input) && typeof input.text === "string" ? input.text.trim() : "";
    // For everybody in a space: it is in their conversation, and has no card.
    if (isItem(input) && (input.shared === true || typeof input.thread_id === "string")) {
      const reply = this.options.unknownReply();
      const created = this.answered(text, reply);
      const thread = this.spaces.ask(created.run, input, reply);
      if (thread instanceof Refused) return refused(thread);
      Object.assign(created.run, { thread_id: thread, private: "blank" });
      this.keep({ ...created.run, question: text });
      return json(201, created);
    }
    const asked = this.options.recordedRequest?.(text) ?? text;
    const recorded = this.runs.find((r) => r.request.trim().toLowerCase() === asked.toLowerCase());
    if (recorded) {
      const created = parse(recorded.created) as { run?: Item; message?: Item };
      if (created.run) created.run = this.given(created.run, input);
      // The message as it was sent, which may be the recorded one in another language.
      if (created.message) created.message.content = text;
      if (created.run?.id) this.streams.set(String(created.run.id), recorded.events);
      if (created.run) {
        this.keep({ ...created.run, question: text });
        this.ask(created.run, text, recorded.events, input);
      }
      return json(201, created);
    }

    const created = this.answered(text, this.options.unknownReply());
    created.run = this.given(created.run, input);
    this.keep({ ...created.run, question: text });
    this.ask(created.run, text, this.streams.get(String(created.run.id)) ?? "", input);
    return json(201, created);
  }

  /** What it was sent with (ADR-0286), and whether everything is accepted in its conversation: as it was sent, or as it
   *  was left before (ADR-0283). */
  private given(run: Item, input: unknown): Item {
    const sent = isItem(input) ? input : {};
    const before = this.lastRun ? this.state.object(`${RUNS}/${this.lastRun}`) : null;
    const goesOn = typeof sent.conversation_id === "string" && before?.accept_all === true;
    this.lastRun = String(run.id);
    return {
      ...run,
      urgent: sent.urgent === true,
      goal: sent.goal === true,
      check: sent.check === true,
      fast: sent.fast === true,
      research: sent.research === true ? "person" : (run.research ?? null),
      thinking:
        sent.thinking === "quick" || sent.thinking === "deep" ? sent.thinking : (run.thinking ?? null),
      accept_all: typeof sent.accept_all === "boolean" ? sent.accept_all : goesOn,
    };
  }

  /** The same message again: what was answered the first time, as another version of it. */
  private anew(id: string): Response {
    const question = this.board.questionOf(id);
    if (question === undefined) return this.refuse("POST /api/v1/runs/{id}/retry");
    const { run } = this.answered(question, this.options.unknownReply());
    const first = this.streams.get(id) ?? this.entries.get(`GET ${RUNS}/${id}/events/stream`)?.body;
    if (typeof first === "string") this.streams.set(String(run.id), first);
    this.keep({ ...run, question });
    this.ask(run, question, this.streams.get(String(run.id)) ?? "", { edits: id });
    return json(200, run);
  }

  /** The same message to other models: each says that this is a demo, as any request nobody recorded. */
  private compare(id: string, input: unknown): Response {
    const question = this.board.questionOf(id);
    const models = isItem(input) && Array.isArray(input.models) ? input.models.filter(isItem) : [];
    if (question === undefined) return this.refuse("POST /api/v1/runs/{id}/compare");
    const started = models.map((m) => {
      const { run } = this.answered(question, this.options.unknownReply());
      const asked: Item = { ...run, model: m.model };
      this.keep({ ...asked, question });
      this.board.add(asked, question, this.streams.get(String(run.id)) ?? "", {
        startedAt: this.now(),
        pace: PACE,
        sent: true,
        edits: id,
        compared: true,
      });
      return asked;
    });
    return json(201, started);
  }

  private compared(id: string): Item[] {
    return this.board.answers(id).map(({ run, status, waits }) => ({
      run_id: run.id,
      model: run.model ?? null,
      provider_kind: null,
      provider_label: null,
      status,
      tokens_in: Number(run.tokens_in ?? 0),
      tokens_out: Number(run.tokens_out ?? 0),
      spent_micros: Number(run.spent_micros ?? 0),
      worked_ms: Number(run.worked_min ?? 0) * 60_000,
      waits,
    }));
  }

  /** The assistant looks for a request: those with one of the words, as it writes them. */
  private find(input: unknown): Response {
    const text = isItem(input) && typeof input.question === "string" ? input.question.trim() : "";
    const shown = this.options.shown ?? ((x: string) => x);
    const places =
      isItem(input) && input.everywhere === true
        ? closest(text, this.options.places?.() ?? []).map((p) => `- [${p.title}](${p.to}): ${p.about}`)
        : [];
    const lines = this.board
      .search(text, shown, true)
      .slice(0, 5)
      .map(
        (r) => `- [${shown(String(r.title))}](/requests/${String(r.run_id)}): ${shown(String(r.question))}`,
      );
    return json(201, this.answered(text, [...places, ...lines].join("\n") || this.options.unknownReply()));
  }

  /** The arrangements that share the most words with what is described, three at most. */
  private suggest(input: unknown): Response {
    const said: Item = isItem(input) ? input : {};
    const question = typeof said.question === "string" ? said.question.trim() : "";
    const lines = closest(
      question,
      this.options.arrangements?.(said.screen === "phone" ? "phone" : "wide") ?? [],
    ).map((a) => `- ${a.id}: ${a.text}`);
    return json(201, this.answered(question, lines.join("\n") || this.options.unknownReply()));
  }

  /** A request made here, with its answer. */
  private answered(text: string, answer: string): { run: Item; message: Item } {
    const at = new Date(this.now()).toISOString();
    const template = (this.runs[0] ? parse(this.runs[0].created) : {}) as { run?: Item; message?: Item };
    const blank = this.contract.blank(this.contract.schema("CreatedRun")) as { run: Item; message: Item };
    const id = this.uuid();
    const created = {
      run: { ...blank.run, ...template.run, id, status: "queued", created_at: at, updated_at: at },
      message: {
        ...blank.message,
        ...template.message,
        id: this.uuid(),
        role: "user",
        content: text,
        created_at: at,
      },
    };
    this.streams.set(
      id,
      sse(
        [
          { type: "run.status", payload: { status: "running" } },
          { type: "message.created", payload: { role: "assistant", content: answer } },
          { type: "run.status", payload: { status: "succeeded" } },
        ],
        at,
      ),
    );
    return created;
  }

  /** A request sent here has its card, or joins the one of the topic it goes on with. */
  private ask(run: Item, text: string, events: string, input: unknown) {
    const sent = isItem(input) ? input : {};
    // The topic it was asked for, or the one it was sent from.
    const topic = [sent.context_id, sent.near_context_id].find((x) => typeof x === "string");
    const edits = typeof sent.edits === "string" ? sent.edits : undefined;
    this.board.add(run, text, events, { startedAt: this.now(), pace: PACE, topic, sent: true, edits });
  }

  /** What the recording says, in the page's language. */
  private inWords(value: unknown): unknown {
    if (!this.options.shown) return value;
    if (typeof value === "string") return this.options.shown(value);
    if (Array.isArray(value)) return value.map((v) => this.inWords(v));
    if (isItem(value)) return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, this.inWords(v)]));
    return value;
  }

  /** A recorded stream in the page's language. */
  private translated(events: string): string {
    if (!this.options.shown) return events;
    return blocks(events)
      .map(
        (b) =>
          `${b.id ? `id: ${b.id}\n` : ""}event: ${b.type}\ndata: ${JSON.stringify(this.inWords(parse(b.data)))}\n\n`,
      )
      .join("");
  }

  /** A run started here can be read, in Activity too, and stopped, like the recorded ones. */
  private keep(run: Item | undefined) {
    if (!run || typeof run.id !== "string") return;
    this.state.put(`${RUNS}/${run.id}`, run);
    const blank = (name: string) => this.contract.blank(this.contract.schema(name)) as Item;
    const events = this.streams.get(run.id) ?? "";
    this.state.put(
      `${ACTIVITY}/${run.id}`,
      graphOf(run, events, { run: blank("ActivityRun"), step: blank("ActivityStep") }),
    );
  }
}
