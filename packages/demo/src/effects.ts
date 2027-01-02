// What a write does in the demo, for the ones a person would look at. Everything else follows the
// contract (api.ts): a change to a recorded thing shows in it, a removal takes it out, and what
// needs a real instance is refused in plain words rather than accepted for nothing.

import { isItem, type Item } from "./contract";
import type { State } from "./state";

/** The demo cannot show this: the page says so. */
export const REFUSED = Symbol("refused");

export interface Write {
  params: Record<string, string>;
  input: Item;
}

type Effect = (s: State, w: Write) => unknown;

const V1 = "/api/v1";
const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const items = (v: unknown): Item[] => list(v).filter(isItem);
const text = (v: unknown): string => (typeof v === "string" ? v : "");

/** Changes the one object a settings page reads, and answers it. */
function settings(path: string, change: (body: Item, w: Write) => void): Effect {
  return (s, w) => {
    const body = s.object(`${V1}${path}`);
    if (!body) return REFUSED;
    change(body, w);
    return body;
  };
}

/** The mode whose settings are the ones in place, as the server works it out (ADR-0097). */
function currentMode(autonomy: Item): unknown {
  const { settings: now } = autonomy;
  const same = ({ settings: wanted }: Item) =>
    isItem(wanted) && isItem(now) && Object.keys(wanted).every((k) => wanted[k] === now[k]);
  return items(autonomy.modes).find(same)?.mode ?? null;
}

/** Adds a new object to the lists of its collection, and answers it. */
function creation(
  schema: string,
  path: string,
  fields: (w: Write, s: State) => Item,
  field?: string,
): Effect {
  return (s, w) => {
    const item = s.make(schema, { ...withoutNulls(w.input), ...fields(w, s) });
    s.file(`${V1}${path}`, item, field);
    return item;
  };
}

/** A field sent as `null` where the API takes it for "not given". */
function withoutNulls(input: Item): Item {
  return Object.fromEntries(Object.entries(input).filter(([, v]) => v !== null && v !== undefined));
}

/** A due date is a day, or a day and a time. */
function due(input: Item): Item {
  if (!("due" in input)) return {};
  const value = text(input.due);
  if (!value) return { due_at: null, due_has_time: false };
  return value.length > 10
    ? { due_at: new Date(value).toISOString(), due_has_time: true }
    : { due_at: `${value}T00:00:00Z`, due_has_time: false };
}

function finished(s: State, input: Item): Item {
  return "status" in input ? { completed_at: input.status === "done" ? s.now() : null } : {};
}

/** The first date of a repetition after `after`: what `crates/tasks/src/repeat.rs` answers. */
export function comesBack(due: string, repeat: string, after: string): string {
  const first = new Date(due);
  const next = new Date(due);
  for (let n = 1; next.toISOString().slice(0, 10) <= after.slice(0, 10) || n === 1; n++) {
    next.setTime(first.getTime());
    if (repeat === "monthly" || repeat === "yearly") {
      const months = first.getUTCMonth() + (repeat === "monthly" ? n : 12 * n);
      const last = new Date(Date.UTC(first.getUTCFullYear(), months + 1, 0)).getUTCDate();
      next.setUTCMonth(months, Math.min(first.getUTCDate(), last));
    } else {
      next.setUTCDate(first.getUTCDate() + n * (repeat === "weekly" ? 7 : repeat === "biweekly" ? 14 : 1));
      if (repeat === "weekdays") while (next.getUTCDay() % 6 === 0) next.setUTCDate(next.getUTCDate() + 1);
    }
  }
  return next.toISOString();
}

/** A task that repeats leaves its next one behind when it is done. */
function repeated(s: State, done: Item): void {
  const { repeat, due_at } = done;
  if (typeof repeat !== "string" || typeof due_at !== "string") return;
  const next = s.make("TaskRow", {
    ...s.contract.known(s.contract.schema("TaskRow"), done),
    id: s.uuid(),
    status: "todo",
    progress: 0,
    completed_at: null,
    due_at: comesBack(due_at, repeat, s.now()),
  });
  s.file(`${V1}/tasks`, next);
  s.change(text(done.id), { repeat: null });
}

/** The whole of a task, kept from its first change so the next ones add to it. */
function task(s: State, id: string): Item | null {
  const path = `${V1}/tasks/${id}`;
  const kept = s.object(path);
  if (kept) return kept;
  const row = s.named(id).find((t) => "subtasks_total" in t);
  if (!row) return null;
  const detail = s.make("TaskDetail", {});
  Object.assign(detail, row);
  const seen = new Map<string, Item>();
  for (const k of s.keysOf(`${V1}/tasks`)) {
    for (const t of items(s.entries.get(k)?.body)) if (t.parent_id === id) seen.set(text(t.id), t);
  }
  detail.subtasks = [...seen.values()];
  s.put(path, detail);
  return detail;
}

/** Adds something to a task's own lists. */
function onTask(schema: string, field: string, count: (n: number) => Item): Effect {
  return (s, w) => {
    const detail = task(s, w.params.id!);
    if (!detail) return REFUSED;
    const added = s.make(schema, w.input);
    const all = [...items(detail[field]), added];
    detail[field] = all;
    s.change(w.params.id!, count(all.length));
    return added;
  };
}

function offTask(field: string, param: string, count: (n: number) => Item): Effect {
  return (s, w) => {
    const detail = task(s, w.params.id!);
    if (!detail) return REFUSED;
    detail[field] = items(detail[field]).filter((v) => v.id !== w.params[param]);
    s.change(w.params.id!, count(list(detail[field]).length));
    return undefined;
  };
}

function birthday(input: Item): Item {
  if (!("birthday" in input)) return {};
  const b = isItem(input.birthday) ? input.birthday : {};
  return { birth_day: b.day ?? null, birth_month: b.month ?? null, birth_year: b.year ?? null };
}

const FORGOTTEN: Item = { chunks: 0, entities: 0, items: 0, messages: 0, sources: 0 };

/** A removal from the memory answers what was forgotten with it. */
function forget(what: string): Effect {
  return (s, w) => (s.drop(w.params.id!) ? { ...FORGOTTEN, [what]: 1 } : REFUSED);
}

function setRule(s: State, name: string, decision: string | null): unknown {
  const body = s.object(`${V1}/tools`);
  const tool = items(body?.tools).find((t) => t.name === name);
  if (!body || !tool) return REFUSED;
  // Without a rule a tool asks, unless it is harmless (crates/agent/src/policy.rs).
  const own = tool.risk === "low" ? "allow" : "ask";
  tool.rule = decision;
  tool.rule_origin = decision === null ? null : "user";
  tool.rule_expires_at = null;
  tool.effective = decision === null || (decision === "allow" && tool.can_allow === false) ? own : decision;
  return body;
}

function halt(field: "halted" | "instance_halted"): Effect {
  return (s, w) => {
    const body = s.object(`${V1}/tools`);
    if (!body) return REFUSED;
    body[field] = w.input.halted === true;
    const me = s.object(`${V1}/me`);
    if (me && field === "instance_halted") me.instance_halted = body[field];
    if (me && field === "halted" && isItem(me.agent)) me.agent.halted = body[field];
    return body;
  };
}

function budgets(change: (all: Item[], w: Write, s: State) => Item[] | null): Effect {
  return (s, w) => {
    const body = s.object(`${V1}/budgets`);
    const next = body ? change(items(body.budgets), w, s) : null;
    if (!body || !next) return REFUSED;
    body.budgets = next;
    return body;
  };
}

const inTrash = (thing: Item) => typeof thing.deleted_at === "string";
const nested = (folder: Item) => (typeof folder.parent_id === "string" ? folder.parent_id : null);
const placed = (file: Item) => (typeof file.folder_id === "string" ? file.folder_id : null);

/** Every folder and file, once, whatever the lists that show it. */
function shelf(s: State): { files: Map<string, Item>; folders: Map<string, Item> } {
  const files = new Map<string, Item>();
  const folders = new Map<string, Item>();
  const keep = (into: Map<string, Item>, all: unknown) => {
    for (const x of items(all)) if (!into.has(text(x.id))) into.set(text(x.id), x);
  };
  for (const k of s.keysOf(`${V1}/folders`)) keep(folders, s.entries.get(k)?.body);
  for (const k of s.keysOf(`${V1}/files`)) {
    const body = s.entries.get(k)?.body;
    if (!isItem(body)) continue;
    keep(folders, body.folders);
    keep(files, body.files);
  }
  return { files, folders };
}

/** Changes files and folders, then makes every list again: each folder, the favorites, the trash; `around.ts` makes the recent ones. */
function arranged<R>(s: State, change: (all: ReturnType<typeof shelf>) => R): R {
  const all = shelf(s);
  const result = change(all);
  const [files, folders] = [[...all.files.values()], [...all.folders.values()]];
  for (const d of folders)
    d.items =
      files.filter((f) => placed(f) === d.id && inTrash(f) === inTrash(d)).length +
      folders.filter((x) => nested(x) === d.id && inTrash(x) === inTrash(d)).length;
  for (const k of s.keysOf(`${V1}/folders`)) {
    const entry = s.entries.get(k);
    if (Array.isArray(entry?.body)) entry.body = folders.filter((d) => !inTrash(d));
  }
  for (const k of s.keysOf(`${V1}/files`)) {
    const body = s.entries.get(k)?.body;
    if (!isItem(body) || !Array.isArray(body.files)) continue;
    const query = new URLSearchParams(k.split("?")[1] ?? "");
    const asked = (name: string) => query.get(name) === "true";
    // What went to the trash inside a folder is shown with that folder.
    const alone = (parent: string | null) => !parent || !inTrash(all.folders.get(parent) ?? {});
    const here = (x: Item, parent: string | null) => {
      if (asked("trash")) return inTrash(x) && alone(parent);
      if (inTrash(x)) return false;
      if (asked("favorites")) return x.favorite === true;
      return parent === (query.get("folder_id") ?? null);
    };
    body.folders = folders.filter((d) => here(d, nested(d)));
    body.files = files.filter((f) => here(f, placed(f)));
  }
  countStorage(s);
  return result;
}

/** A folder that opens empty, with the way to it. */
function openFolder(s: State, folder: Item) {
  const above = nested(folder) ? s.object(`${V1}/files?folder_id=${text(folder.parent_id)}`) : null;
  const listing = s.make("FolderListing", { folder, workspace_id: folder.workspace_id });
  listing.path = [...items(above?.path), ...(isItem(above?.folder) ? [above.folder] : [])];
  s.put(
    `${V1}/files?folder_id=${text(folder.id)}&workspace_id=${encodeURIComponent(text(folder.workspace_id))}`,
    listing,
  );
}

function folder(change: (w: Write, s: State) => Item): Effect {
  return (s, w) =>
    arranged(s, ({ folders }) => {
      const found = folders.get(w.params.id!);
      return found ? Object.assign(found, change(w, s)) : REFUSED;
    });
}

/** A name nobody has there: "Trip (2)", "plan (2).md". */
function freeName(name: string, taken: string[]): string {
  const dot = name.lastIndexOf(".");
  const [start, end] = dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ""];
  let free = name;
  for (let n = 2; taken.includes(free.toLowerCase()); n++) free = `${start} (${n})${end}`;
  return free;
}

/** Several files and folders at once, as `crates/files/src/arrange.rs` does it. */
function arrangeFiles(s: State, { input }: Write): unknown {
  const chosen = (ids: unknown, from: Map<string, Item>): Item[] =>
    list(ids).flatMap<Item>((id) => from.get(text(id)) ?? []);
  const to = typeof input.folder_id === "string" ? input.folder_id : null;
  const done: Item = { done: 0, taken: [], failed: [], files: [], folders: [] };
  return arranged(s, ({ files, folders }) => {
    const [someFiles, someFolders] = [chosen(input.files, files), chosen(input.folders, folders)];
    const some = [...someFolders, ...someFiles];
    done.done = some.length;
    const inside = (id: unknown, held: (x: Item) => void) => {
      for (const f of files.values()) if (placed(f) === id) held(f);
      for (const d of folders.values())
        if (nested(d) === id) {
          held(d);
          inside(d.id, held);
        }
    };
    if (input.action === "trash" || input.action === "restore") {
      const deleted_at = input.action === "trash" ? s.now() : null;
      for (const x of some) {
        x.deleted_at = deleted_at;
        if (someFolders.includes(x)) inside(x.id, (held) => (held.deleted_at = deleted_at));
      }
      return done;
    }
    if (input.action === "delete") {
      for (const x of some) {
        if (someFolders.includes(x))
          inside(x.id, (held) => void (files.delete(text(held.id)) || folders.delete(text(held.id))));
        files.delete(text(x.id));
        folders.delete(text(x.id));
      }
      return done;
    }
    const isFolder = (x: Item) => someFolders.includes(x);
    const parentOf = (x: Item) => (isFolder(x) ? nested(x) : placed(x));
    const beside = (x: Item) =>
      [...(isFolder(x) ? folders : files).values()].filter(
        (o) => o !== x && !inTrash(o) && ("parent_id" in o ? nested(o) : placed(o)) === to,
      );
    const same = (x: Item) =>
      beside(x).find((o) => text(o.name).toLowerCase() === text(x.name).toLowerCase());
    const clashes = some.filter((x) => parentOf(x) !== to && same(x));
    if (clashes.length > 0 && !input.when_taken) {
      return { ...done, done: 0, taken: clashes.map((x) => ({ name: x.name, folder: isFolder(x) })) };
    }
    for (const x of some) {
      const clash = parentOf(x) === to ? undefined : same(x);
      if (clash && input.when_taken === "skip") {
        done.done = Number(done.done) - 1;
        continue;
      }
      if (clash && input.when_taken === "replace") clash.deleted_at = s.now();
      const names = beside(x).map((o) => text(o.name).toLowerCase());
      const copied = input.action === "copy";
      if (copied && parentOf(x) === to) names.push(text(x.name).toLowerCase());
      const name = freeName(text(x.name), names);
      const place = isFolder(x) ? { parent_id: to } : { folder_id: to };
      const now: Item = copied ? { ...x, id: s.uuid(), favorite: false, created_at: s.now() } : x;
      Object.assign(now, place, { name, updated_at: s.now() });
      (isFolder(x) ? folders : files).set(text(now.id), now);
      list(isFolder(x) ? done.folders : done.files).push(now.id);
      if (copied && isFolder(x)) openFolder(s, now);
      const content = s.entries.get(`GET ${V1}/files/${text(x.id)}/content`);
      if (copied && content) s.entries.set(`GET ${V1}/files/${text(now.id)}/content`, content);
    }
    return done;
  });
}

/** The text of a file, saved as its new version; the versions before keep theirs. */
export function saveText(s: State, id: string, content: string): unknown {
  const path = `${V1}/files/${id}`;
  const file = fileOf(s, id);
  const before = s.entries.get(`GET ${path}/content`);
  if (!file || !before) return REFUSED;
  const version = Number(file.current_version) + 1;
  s.entries.set(`GET ${path}/content?version=${version - 1}`, before);
  s.entries.set(`GET ${path}/content`, { ...before, body: content });
  const size = new TextEncoder().encode(content).length;
  const versions = items(s.entries.get(`GET ${path}/versions`)?.body);
  const latest = s.make("FileVersion", { version, size, mime: file.mime, sha256: file.sha256 });
  s.put(`${path}/versions`, [latest, ...versions]);
  s.change(id, { current_version: version, versions: versions.length + 1, size });
  countStorage(s);
  return file;
}

function fileOf(s: State, id: string): Item | undefined {
  return s.named(id).find((f) => "current_version" in f);
}

/** Changes a file, and shows it in its folder, among the favorites or in the trash. */
function file(change: (w: Write, s: State) => Item): Effect {
  return (s, w) =>
    arranged(s, ({ files }) => {
      const found = files.get(w.params.id!);
      return found ? Object.assign(found, change(w, s)) : REFUSED;
    });
}

/** What the files take, the trash included. */
function countStorage(s: State) {
  const usage = s.object(`${V1}/files/usage`);
  if (!usage) return;
  const files = new Map<unknown, Item>();
  for (const k of s.keysOf(`${V1}/files`)) {
    const body = s.entries.get(k)?.body;
    if (isItem(body)) for (const f of items(body.files)) files.set(f.id, f);
  }
  const taken = (all: Item[]) => all.reduce((sum, f) => sum + Number(f.size), 0);
  usage.used = taken([...files.values()]);
  usage.in_trash = taken([...files.values()].filter((f) => typeof f.deleted_at === "string"));
}

/** Every notice of the inbox, whatever the lists that show it. */
function notices(s: State): Item[] {
  const all = new Map<unknown, Item>();
  for (const k of s.keysOf(`${V1}/notifications`)) {
    const body = s.entries.get(k)?.body;
    if (isItem(body)) for (const n of items(body.items)) all.set(n.id, n);
  }
  return [...all.values()].sort((a, b) => text(b.created_at).localeCompare(text(a.created_at)));
}

/** What the inbox and each of its subjects count, once something in it changed. */
function countInbox(s: State) {
  const all = notices(s);
  const unread = (of: Item[]) => of.filter((n) => typeof n.read_at !== "string").length;
  for (const subject of items(s.entries.get(`GET ${V1}/subjects`)?.body)) {
    const own = all.filter((n) => n.subject_id === subject.id);
    Object.assign(subject, {
      unread: unread(own),
      total: own.length,
      last_at: own[0]?.created_at ?? null,
      last_title: own[0]?.title ?? null,
      last_body: own[0]?.body ?? null,
    });
  }
  const count = {
    unread: unread(all),
    pending_approvals: items(s.entries.get(`GET ${V1}/approvals`)?.body).length,
    pending_proposals: 0,
  };
  for (const k of [`GET ${V1}/notifications/count`, ...s.keysOf(`${V1}/notifications`)]) {
    const body = s.entries.get(k)?.body;
    if (isItem(body)) Object.assign(body, count);
  }
}

/** Marks notices as read, and answers how many were not. */
function read(which: (n: Item, w: Write) => boolean): Effect {
  return (s, w) => {
    const now = notices(s).filter((n) => typeof n.read_at !== "string" && which(n, w));
    for (const n of now) s.change(text(n.id), { read_at: s.now() });
    countInbox(s);
    return { updated: now.length };
  };
}

/** A card that proposes a setting (ADR-0140): here, only the one that puts a hidden feature back in the menus changes something. */
const decided =
  (status: "accepted" | "declined"): Effect =>
  (s, w) => {
    const card = s.object(`${V1}/proposals/${w.params.id!}`);
    if (!card || (status === "accepted" && card.kind !== "show")) return REFUSED;
    const user = s.object(`${V1}/me`)?.user;
    if (status === "accepted" && isItem(user) && isItem(user.preferences)) {
      const hidden = list(user.preferences.hidden_features).filter((f) => f !== card.target);
      user.preferences = { ...user.preferences, hidden_features: hidden };
    }
    Object.assign(card, { status, step: "answered", decided_at: s.now() });
    return card;
  };

/** What an action does here once it is allowed, by its tool. */
const ALLOWED: Record<string, (s: State, args: Item) => void> = {
  delete_task: (s, args) => {
    s.drop(text(args.id));
    s.entries.delete(`GET ${V1}/tasks/${text(args.id)}`);
  },
};

const run =
  (change: Item): Effect =>
  (s, w) => {
    const found = s.change(w.params.id!, change).find((r) => "last_seq" in r);
    return found ?? REFUSED;
  };

export const EFFECTS: Record<string, Effect> = {
  // ── The person ─────────────────────────────────────────────────────────────
  "PATCH /api/v1/me": settings("/me", (me, { input }) => {
    if (!isItem(me.user)) return;
    const { preferences, ...rest } = withoutNulls(input);
    // Only the choices that are sent change.
    const kept = isItem(me.user.preferences) ? me.user.preferences : {};
    const chosen = isItem(preferences) ? { preferences: { ...kept, ...preferences } } : {};
    me.user = { ...me.user, ...rest, ...chosen };
  }),
  "PUT /api/v1/me/avatar": settings("/me", (me, { input }) => {
    if (isItem(me.user)) me.user = { ...me.user, avatar: { drawn: input.drawn ?? null, picture_url: null } };
  }),

  // Learned by this very device: the demo's own page has the engine too (ADR-0146).
  "PUT /api/v1/voice/wake": settings("/voice/wake", (w, { input }) => {
    w.phrase = input;
  }),
  "DELETE /api/v1/voice/wake": settings("/voice/wake", (w) => {
    w.phrase = null;
  }),

  "POST /api/v1/proposals/{id}/accept": decided("accepted"),
  "POST /api/v1/proposals/{id}/decline": decided("declined"),

  // ── Permissions and limits ─────────────────────────────────────────────────
  "PUT /api/v1/tools/{name}/policy": (s, w) => setRule(s, w.params.name!, text(w.input.decision)),
  "DELETE /api/v1/tools/{name}/policy": (s, w) => setRule(s, w.params.name!, null),
  "PUT /api/v1/agent/halt": halt("halted"),
  "PUT /api/v1/admin/agents/halt": halt("instance_halted"),
  "POST /api/v1/budgets": budgets((all, w, s) => [
    ...all,
    s.make("BudgetDto", {
      alert_percent: 80,
      applies_to_you: true,
      editable: true,
      period_start: s.now(),
      ...withoutNulls(w.input),
    }),
  ]),
  "PATCH /api/v1/budgets/{id}": budgets((all, w) =>
    all.some((b) => b.id === w.params.id)
      ? all.map((b) => (b.id === w.params.id ? { ...b, ...withoutNulls(w.input) } : b))
      : null,
  ),
  "DELETE /api/v1/budgets/{id}": budgets((all, w) =>
    all.some((b) => b.id === w.params.id) ? all.filter((b) => b.id !== w.params.id) : null,
  ),

  // ── Models ─────────────────────────────────────────────────────────────────
  "PUT /api/v1/admin/models/choice": settings("/admin/models/settings", (m, { input }) => {
    m.choice = { mode: input.mode, models: list(input.models) };
  }),
  "PUT /api/v1/admin/models/code": settings("/admin/models/settings", (m, { input }) => {
    m.code_on_performance = input.enabled === true;
  }),
  "PUT /api/v1/models/choice": settings("/models/choice", (m, { input }) => {
    const { provider_id, model } = input;
    const chosen = items(m.models).find((c) => c.provider_id === provider_id && c.model === model);
    m.kept = { model, provider_id, provider_label: chosen?.provider_label ?? null, refused_here_only: false };
  }),
  "DELETE /api/v1/models/choice": (s) => {
    const body = s.object(`${V1}/models/choice`);
    if (!body) return REFUSED;
    body.kept = null;
    return undefined;
  },
  "PUT /api/v1/models/profile": settings("/models/profiles", (m, { input }) => {
    m.profile = input.profile ?? null;
    m.effective = input.profile ?? m.workspace ?? "balanced";
  }),
  "PUT /api/v1/models/profiles/{profile}/routes": settings("/models/profiles", (m, { input, params }) => {
    const route = (r: Item, position: number, light: boolean) => ({
      light,
      model: r.model,
      position,
      profile: params.profile,
      provider_id: r.provider_id,
      workspace_id: input.workspace_id ?? null,
    });
    const others = items(m.routes).filter(
      (r) => r.profile !== params.profile || (r.workspace_id ?? null) !== (input.workspace_id ?? null),
    );
    m.routes = [
      ...others,
      ...items(input.models).map((r, i) => route(r, i, false)),
      ...(isItem(input.light) ? [route(input.light, 0, true)] : []),
    ];
  }),
  "PUT /api/v1/models/uses/{use}/routes": (s, { input, params }) => {
    const uses = items(s.entries.get(`GET ${V1}/models/uses`)?.body);
    const one = uses.find((u) => u.use === params.use);
    if (!one) return REFUSED;
    const space = input.workspace_id ?? null;
    const others = items(one.routes).filter((r) => (r.workspace_id ?? null) !== space);
    const chosen = items(input.models).map((r, position): Item => ({ ...r, position, workspace_id: space }));
    one.routes = [...others, ...chosen];
    const first = chosen[0] ?? others[0];
    if (first) one.current = { provider_id: first.provider_id, model: first.model };
    return uses;
  },
  "POST /api/v1/models/prices": creation("PriceDto", "/models/prices", (w, s) => ({
    currency: s.object(`${V1}/budgets`)?.currency ?? "USD",
    effective_from: w.input.effective_from ?? s.now(),
  })),

  // ── Notifications ──────────────────────────────────────────────────────────
  "PUT /api/v1/notifications/settings": (s, w) => {
    const body = s.object(`${V1}/notifications/settings`);
    if (!body || !isItem(body.settings)) return REFUSED;
    body.settings = { ...body.settings, ...w.input };
    return body.settings;
  },
  // Those named, or all of them.
  "POST /api/v1/notifications/read": read((n, { input }) => !input.ids || list(input.ids).includes(n.id)),
  // What is open on screen says it by itself: refused, every visitor read an error nobody had asked for.
  "POST /api/v1/notifications/seen": read((n, { input }) => {
    const { kind, id, url } = isItem(n.subject) ? n.subject : ({} as Item);
    return kind === input.kind && (id ?? url ?? null) === (input.id ?? null);
  }),
  "POST /api/v1/subjects/{id}/read": read((n, { params }) => n.subject_id === params.id),
  "POST /api/v1/notifications/{id}/reminders": (s, { params, input }) => {
    const soon = new Date(Date.parse(s.now()) + 3_600_000).toISOString();
    s.change(params.id!, { next_reminder_at: input.on === true ? soon : null });
    return undefined;
  },
  "DELETE /api/v1/notifications/{id}": (s, w) => {
    if (!s.drop(w.params.id!)) return REFUSED;
    countInbox(s);
    return undefined;
  },
  // One answer for those asked at the same time, or for this one alone.
  "POST /api/v1/approvals/{id}/decide": (s, { params, input }) => {
    const waiting = items(s.entries.get(`GET ${V1}/approvals`)?.body);
    const one = waiting.find((a) => a.id === params.id);
    if (!one) return REFUSED;
    const allowed = input.approve === true;
    for (const a of input.all === true ? waiting.filter((a) => a.batch_id === one.batch_id) : [one]) {
      Object.assign(a, {
        status: allowed ? "approved" : "denied",
        remember: allowed ? text(input.remember) || "once" : null,
        decided_at: s.now(),
      });
      s.drop(text(a.id));
      if (allowed) ALLOWED[text(a.tool)]?.(s, isItem(a.arguments) ? a.arguments : {});
    }
    if (allowed && input.remember === "always") setRule(s, text(one.tool), "allow");
    countInbox(s);
    return one;
  },

  // ── Administration ─────────────────────────────────────────────────────────
  "PUT /api/v1/admin/autonomy": settings("/admin/autonomy", (b, { input }) => {
    b.settings = input;
    b.mode = currentMode(b);
  }),
  "PUT /api/v1/admin/autonomy/mode": (s, { input }) => {
    const b = s.object(`${V1}/admin/autonomy`);
    const chosen = items(b?.modes).find((m) => m.mode === input.mode);
    if (!b || !chosen) return REFUSED;
    b.settings = { ...(chosen.settings as Item) };
    if (b.learning_changeable === true) b.learning = chosen.learning;
    if (input.open_features === true && chosen.opens_features === true && isItem(b.features)) {
      b.features = { ...b.features, internet: true, browser: true, workshop: true };
      const sandbox = s.object(`${V1}/admin/sandbox`);
      if (sandbox) Object.assign(sandbox, { features: b.features, chosen: true });
    }
    b.mode = currentMode(b);
    return b;
  },
  "PUT /api/v1/admin/sandbox": settings("/admin/sandbox", (b, { input }) => {
    b.features = input;
    b.chosen = true;
  }),
  // One list, but each feature keeps the switch it has (ADR-0157).
  "PUT /api/v1/admin/features/{id}": (s, { input, params }) => {
    const all = items(s.entries.get(`GET ${V1}/admin/features`)?.body);
    const one = all.find((f) => f.id === params.id);
    if (!one || one.fixed) return REFUSED;
    one.on = input.on === true;
    const sandbox = s.object(`${V1}/admin/sandbox`);
    if (sandbox && isItem(sandbox.features) && text(one.id) in sandbox.features) {
      const features: Item = { ...sandbox.features, [text(one.id)]: one.on };
      // The browser reaches pages through the internet access of programs.
      if (one.id === "browser" && one.on) features.internet = true;
      if (one.id === "internet" && !one.on) features.browser = false;
      Object.assign(sandbox, { features, chosen: true });
      for (const f of all) if (text(f.id) in features) f.on = features[text(f.id)];
    }
    return all;
  },
  // Nobody is there to answer: it stays asked for.
  "POST /api/v1/features/{id}/ask": (s, { params }) => {
    const all = items(s.entries.get(`GET ${V1}/features`)?.body);
    const one = all.find((f) => f.id === params.id);
    if (!one || one.askable !== true) return REFUSED;
    one.asked_at = new Date().toISOString();
    return all;
  },
  "PUT /api/v1/admin/server/backups": settings("/admin/server", (b, { input }) => {
    b.backups = { ...(isItem(b.backups) ? b.backups : {}), ...input };
  }),
  // It would be the work of a model.
  "POST /api/v1/admin/updates/notes": () => REFUSED,
  "PUT /api/v1/admin/updates/checks": settings("/admin/updates", (b, { input }) => {
    b.checks_on = input.on === true;
  }),
  "DELETE /api/v1/browser/recordings": (s) => {
    const body = s.object(`${V1}/browser/settings`);
    if (!body) return REFUSED;
    const deleted = body.kept;
    Object.assign(body, { kept: 0, kept_bytes: 0 });
    return { deleted };
  },

  // ── Memory and people ──────────────────────────────────────────────────────
  "PUT /api/v1/memory/private": settings("/memory/status", (b, { input }) => {
    b.private_mode = input.on === true;
  }),
  "POST /api/v1/memory/items": (s, w) => {
    const item = s.make("MemoryItem", {
      layer: "semantic",
      sensitivity: "normal",
      importance: 0.5,
      ...withoutNulls(w.input),
      status: "confirmed",
      confidence: 1,
      author: "user",
      owned: true,
      mentions: 1,
      version: 1,
    });
    s.file(`${V1}/memory/items`, item);
    return { outcome: "created", item };
  },
  "POST /api/v1/memory/items/{id}/confirm": (s, w) =>
    s.change(w.params.id!, { status: "confirmed", confidence: 1 })[0] ?? REFUSED,
  "DELETE /api/v1/memory/items/{id}": forget("items"),
  "DELETE /api/v1/memory/sources/{id}": forget("sources"),
  "POST /api/v1/memory/contexts": creation("Context", "/memory/contexts", (w) => ({
    kind: w.input.kind ?? "topic",
  })),
  "PATCH /api/v1/memory/contexts/{id}": (s, w) => {
    const { archived, ...rest } = withoutNulls(w.input);
    const patch = archived === undefined ? rest : { ...rest, archived_at: archived ? s.now() : null };
    const context = s.change(w.params.id!, patch).find((c) => "memory_count" in c);
    if (!context) return REFUSED;
    s.file(`${V1}/memory/contexts`, context);
    return context;
  },
  "DELETE /api/v1/memory/contexts/{id}": (s, w) => (s.drop(w.params.id!) ? { ...FORGOTTEN } : REFUSED),
  "POST /api/v1/memory/sources/note": (s, w) => {
    const body = text(w.input.text);
    const source = s.make("Source", {
      ...withoutNulls(w.input),
      title: text(w.input.title) || body.slice(0, 60),
      kind: "note",
      mime: "text/plain",
      bytes: body.length,
      chunks: 1,
      status: "ready",
      owned: true,
      version: 1,
      indexed_at: s.now(),
    });
    s.file(`${V1}/memory/sources`, source);
    return { queued: false, source };
  },
  "POST /api/v1/memory/search": (s, w) => {
    // Every word asked, in any order, in the language of the page: enough to find what the demo remembers.
    const words = text(w.input.query).toLowerCase().split(/\s+/).filter(Boolean);
    const seen = new Set<unknown>();
    const hits: Item[] = [];
    for (const k of s.keysOf(`${V1}/memory/items`)) {
      for (const m of items(s.entries.get(k)?.body)) {
        const content = s.shown(text(m.content));
        if (seen.has(m.id) || !words.every((x) => content.toLowerCase().includes(x))) continue;
        seen.add(m.id);
        hits.push({
          id: m.id,
          kind: "memory",
          content,
          context_id: m.context_id ?? null,
          layer: m.layer,
          score: 1,
          status: m.status,
          citation: { knowledge: false, observed_at: m.observed_at },
        });
      }
    }
    const limit = typeof w.input.limit === "number" ? w.input.limit : 30;
    return { hits: hits.slice(0, limit), strategy: "lexical" };
  },
  "POST /api/v1/people": (s, w) => {
    const input = withoutNulls(w.input);
    const name = text(input.name) || [input.first_name, input.last_name].filter(Boolean).join(" ");
    const person = s.make("Person", {
      ...input,
      ...birthday(w.input),
      name,
      owned: true,
      entity_id: s.uuid(),
    });
    s.file(`${V1}/people`, person);
    return person;
  },
  "PATCH /api/v1/people/{id}": (s, w) =>
    s
      .change(
        w.params.id!,
        { ...s.contract.known(s.contract.schema("Person"), w.input), ...birthday(w.input) },
        "entity_id",
      )
      .find((p) => "aliases" in p) ?? REFUSED,

  // ── Tasks, reminders and automations ───────────────────────────────────────
  "POST /api/v1/tasks": (s, w) => {
    const row = s.make("TaskRow", {
      status: "todo",
      ...withoutNulls(w.input),
      ...due(w.input),
      ...finished(s, w.input),
      can_edit: true,
    });
    s.file(`${V1}/tasks`, row);
    const parent = typeof row.parent_id === "string" ? task(s, row.parent_id) : null;
    if (parent) {
      parent.subtasks = [...items(parent.subtasks).filter((t) => t.id !== row.id), row];
      s.change(text(row.parent_id), { subtasks_total: list(parent.subtasks).length });
    }
    return row;
  },
  "PATCH /api/v1/tasks/{id}": (s, w) => {
    const patch = {
      ...s.contract.known(s.contract.schema("TaskRow"), w.input),
      ...due(w.input),
      ...finished(s, w.input),
    };
    // Kept whole first: a list it leaves (done, in a list of those to do) no longer has it.
    const detail = task(s, w.params.id!);
    if (!detail) return REFUSED;
    const wasDone = detail.status === "done";
    s.change(w.params.id!, patch);
    if (w.input.status === "done" && !wasDone) repeated(s, detail);
    const row = s.contract.known(s.contract.schema("TaskRow"), detail);
    s.file(`${V1}/tasks`, row);
    return row;
  },
  "POST /api/v1/tasks/{id}/links": onTask("Link", "link_list", (links) => ({ links })),
  "DELETE /api/v1/tasks/{id}/links/{link_id}": offTask("link_list", "link_id", (links) => ({ links })),
  "POST /api/v1/tasks/{id}/reminders": onTask("Reminder", "reminders", (n) => ({ has_reminder: n > 0 })),
  "DELETE /api/v1/tasks/{id}/reminders/{reminder_id}": offTask("reminders", "reminder_id", (n) => ({
    has_reminder: n > 0,
  })),
  "POST /api/v1/tasks/{id}/dependencies": (s, w) => {
    const detail = task(s, w.params.id!);
    const other = s.named(text(w.input.depends_on)).find((t) => "subtasks_total" in t);
    if (!detail || !other) return REFUSED;
    const { id, title, status } = other;
    detail.depends_on = [...items(detail.depends_on).filter((t) => t.id !== id), { id, title, status }];
    s.change(w.params.id!, { blocked: status !== "done" });
    return undefined;
  },
  "DELETE /api/v1/tasks/{id}/dependencies/{depends_on}": offTask("depends_on", "depends_on", (n) => ({
    blocked: n > 0,
  })),
  "POST /api/v1/task-lists": creation("TaskList", "/task-lists", () => ({ can_edit: true })),
  "PATCH /api/v1/task-lists/{id}": (s, w) => {
    const { archived, ...rest } = withoutNulls(w.input);
    const patch = archived === undefined ? rest : { ...rest, archived_at: archived ? s.now() : null };
    const found = s.change(w.params.id!, patch).find((l) => "open_tasks" in l);
    if (!found) return REFUSED;
    s.file(`${V1}/task-lists`, found);
    return found;
  },
  "POST /api/v1/task-labels": creation("Label", "/task-labels", () => ({})),
  "POST /api/v1/reminders": creation("PersonalReminder", "/reminders", ({ input }) => ({
    next_at: input.at,
  })),
  // The ones named take the places they had among themselves; the first that answers is the default.
  "PUT /api/v1/providers/order": (s, w) => {
    const ids = Array.isArray(w.input.ids) ? w.input.ids.map(text) : [];
    for (const k of s.keysOf(`${V1}/providers`)) {
      const list = s.entries.get(k)?.body;
      if (!Array.isArray(list)) continue;
      const all = list as Item[];
      const places = all.flatMap((p, i) => (ids.includes(text(p.id)) ? [i] : []));
      const moved = ids.flatMap((id) => all.filter((p) => p.id === id));
      const first = moved.find((p) => p.enabled === true && text(p.default_model) !== "");
      places.forEach((place, i) => (all[place] = { ...moved[i]!, is_default: moved[i] === first }));
    }
    return undefined;
  },
  "POST /api/v1/automations": creation("Automation", "/automations", (_, s) => ({
    status: "active",
    starts_at: s.now(),
  })),
  "PUT /api/v1/automations/{id}/paused": (s, w) =>
    s.change(w.params.id!, { status: w.input.paused === true ? "paused" : "active" })[0] ?? REFUSED,
  "PUT /api/v1/automations/{id}/rules": (s, w) =>
    s.change(w.params.id!, { action_config: text(w.input.rules) ? { rules: text(w.input.rules) } : {} })[0] ??
    REFUSED,
  "PUT /api/v1/automations/{id}/in-brief": (s, w) =>
    s.change(w.params.id!, { in_brief: w.input.in_brief === true ? "told" : "apart" })[0] ?? REFUSED,
  "PUT /api/v1/automations/{id}/script/always": (s, w) =>
    s.change(w.params.id!, { script_always: w.input.always === true })[0] ?? REFUSED,

  // ── Calendar ───────────────────────────────────────────────────────────────
  "POST /api/v1/calendar/events": (s, w) => {
    const calendars = items(s.object(`${V1}/calendar/accounts`)?.calendars);
    const event = s.make("CalendarEvent", {
      calendar_id: text(calendars.find((c) => c.is_primary === true)?.id),
      ...withoutNulls(w.input),
      rrule: typeof w.input.repeat === "string" ? `FREQ=${w.input.repeat.toUpperCase()}` : null,
    });
    s.put(`${V1}/calendar/events/${text(event.id)}`, event);
    placeEvent(s, event);
    return event;
  },
  "PATCH /api/v1/calendar/events/{id}": (s, w) => {
    const event = s.object(`${V1}/calendar/events/${w.params.id!}`);
    if (!event) return REFUSED;
    Object.assign(event, s.contract.known(s.contract.schema("CalendarEvent"), w.input));
    if ("repeat" in w.input) {
      event.rrule = typeof w.input.repeat === "string" ? `FREQ=${w.input.repeat.toUpperCase()}` : null;
    }
    placeEvent(s, event);
    return event;
  },
  "DELETE /api/v1/calendar/events/{id}": (s, w) => {
    s.entries.delete(`GET ${V1}/calendar/events/${w.params.id!}`);
    return s.drop(w.params.id!, "event_id") ? undefined : REFUSED;
  },

  // ── Files, spaces and skills ───────────────────────────────────────────────
  "POST /api/v1/folders": (s, w) =>
    arranged(s, ({ folders }) => {
      const made = s.make("Folder", { ...w.input, can_edit: true });
      folders.set(text(made.id), made);
      openFolder(s, made);
      return made;
    }),
  "PATCH /api/v1/folders/{id}": folder(({ input }) => ({
    ...withoutNulls(input),
    ...("parent_id" in input ? { parent_id: input.parent_id } : {}),
  })),
  "PUT /api/v1/folders/{id}/favorite": folder(({ input }) => ({ favorite: input.favorite === true })),
  "DELETE /api/v1/folders/{id}": folder((_, s) => ({ deleted_at: s.now() })),
  "POST /api/v1/folders/{id}/restore": folder(() => ({ deleted_at: null })),
  "POST /api/v1/files/arrange": arrangeFiles,
  "PATCH /api/v1/files/{id}": file(({ input }) => ({
    ...withoutNulls(input),
    // Nowhere else than at the root when it is `null`.
    ...("folder_id" in input ? { folder_id: input.folder_id } : {}),
  })),
  "PUT /api/v1/files/{id}/favorite": file(({ input }) => ({ favorite: input.favorite === true })),
  "DELETE /api/v1/files/{id}": file((_, s) => ({ deleted_at: s.now() })),
  "POST /api/v1/files/{id}/restore": file(() => ({ deleted_at: null })),
  "POST /api/v1/files/{id}/versions/{version}/restore": (s, { params }) => {
    const before = s.entries.get(`GET ${V1}/files/${params.id!}/content?version=${params.version!}`);
    return before ? saveText(s, params.id!, text(before.body)) : REFUSED;
  },
  "DELETE /api/v1/files/{id}/forever": (s, w) => {
    const id = w.params.id!;
    const was = s.drop(id);
    if (!was) return REFUSED;
    // What a conversation says in its place.
    s.entries.set(`GET ${V1}/files/${id}/gone`, {
      status: 200,
      type: "application/json",
      body: {
        id,
        name: was.name,
        mime: was.mime ?? "application/octet-stream",
        deleted_at: was.deleted_at ?? s.now(),
      },
    });
    countStorage(s);
    return undefined;
  },
  "POST /api/v1/files/rules": creation("FileRule", "/files/rules", () => ({})),
  // A rule sorts what is at the top: the files of the demo are in folders already.
  "POST /api/v1/files/rules/preview": () => ({ files: [], total: 0 }),
  "POST /api/v1/files/rules/{id}/run": () => ({ moved: 0, suggested: 0 }),
  "POST /api/v1/files/tidy": (s) => {
    const places = s.object(`${V1}/files/places`);
    const files = Number(places?.loose ?? 0);
    if (places) places.loose = 0;
    return { files };
  },
  "POST /api/v1/files/trash/empty": (s) => {
    let files = 0;
    for (const k of s.keysOf(`${V1}/files`)) {
      const body = s.entries.get(k)?.body;
      if (!isItem(body) || !k.includes("trash=true")) continue;
      files += items(body.files).length;
      Object.assign(body, { files: [], folders: [] });
    }
    countStorage(s);
    return { files };
  },
  "PATCH /api/v1/workspaces/{id}": (s, w) =>
    s.change(w.params.id!, { name: w.input.name, default_name: false }).length > 0 ? undefined : REFUSED,
  "PUT /api/v1/workspaces/{id}/icon": (s, w) => {
    const icon = { color: w.input.color ?? null, symbol: w.input.symbol ?? null, picture_url: null };
    return s.change(w.params.id!, { icon }).length > 0 ? undefined : REFUSED;
  },
  "POST /api/v1/skills": creation("Skill", "/skills", () => ({
    status: "active",
    source: "user",
    version: 1,
  })),
  // One that came with Bragnan becomes the person's once they change it.
  "PUT /api/v1/skills/{id}": (s, w) => {
    const changed = s.change(w.params.id!, w.input).filter((i) => "instructions" in i);
    for (const i of changed) if (isItem(i.shipped)) i.shipped = { ...i.shipped, edited: true };
    return changed[0] ?? REFUSED;
  },
  // An earlier text comes back as the latest one, and the one it replaces joins the history.
  "POST /api/v1/skills/{id}/versions/{version}/restore": (s, w) => {
    const path = `${V1}/skills/${w.params.id!}/versions`;
    const history = items(s.entries.get(`GET ${path}`)?.body);
    const wanted = history.find((v) => String(v.version) === w.params.version);
    const skill = s.named(w.params.id!).find((i) => "instructions" in i);
    if (!wanted || !skill) return REFUSED;
    const { version, name, description, instructions, tools, changed_by, restored_from, changed_at } = skill;
    const replaced = {
      version,
      name,
      description,
      instructions,
      tools,
      changed_by,
      restored_from,
      changed_at,
    };
    s.put(path, [{ ...replaced, reason: skill.change_reason ?? null }, ...history]);
    return s.change(w.params.id!, {
      description: wanted.description,
      instructions: wanted.instructions,
      tools: wanted.tools,
      version: Number(version) + 1,
      restored_from: wanted.version,
      changed_by: "user",
      change_reason: null,
      learned: false,
      changed_at: s.now(),
    })[0];
  },
  // The recording has their changed words only, and the catalog is another server.
  "POST /api/v1/skills/shipped/{name}/restore": () => REFUSED,
  "POST /api/v1/skills/{id}/publish": () => REFUSED,

  // ── Vault ──────────────────────────────────────────────────────────────────
  "POST /api/v1/vault/items": creation("VaultItem", "/vault/items", ({ input }, s) => {
    // What was typed is not kept: the demo has no vault to put it in.
    const fields = isItem(input.fields) ? input.fields : {};
    const number = text(fields.number).replace(/\D/g, "");
    const me = s.object(`${V1}/me`)?.user;
    const named = Array.isArray(input.extra) ? input.extra.filter(isItem) : [];
    return {
      has_totp: text(fields.totp) !== "",
      extra: named.map((f, i) => ({ id: `field-${i}`, label: text(f.label) })),
      owner_name: isItem(me) ? me.display_name : null,
      ...(number
        ? { card: { brand: number.startsWith("4") ? "visa" : "card", last4: number.slice(-4) } }
        : {}),
    };
  }),
  "PUT /api/v1/vault/cards/{id}/limits": (s, w) => {
    const limits = ["payment", "day", "week", "month", "total"]
      .filter((period) => text(w.input[period]) !== "")
      .map((period) => ({ period, amount: text(w.input[period]), spent: null }));
    const card = { card_id: w.params.id, currency: text(w.input.currency), limits };
    for (const k of s.keysOf(`${V1}/vault/card-limits`)) {
      const entry = s.entries.get(k)!;
      entry.body = [...items(entry.body).filter((c) => c.card_id !== w.params.id), card];
    }
    return card;
  },
  "POST /api/v1/vault/purchase-rules": creation("PurchaseRule", "/vault/purchase-rules", () => ({
    spent_this_month: "0.00",
  })),

  // ── Runs ───────────────────────────────────────────────────────────────────
  "POST /api/v1/runs/{id}/cancel": run({ cancel_requested: true }),
  "POST /api/v1/runs/{id}/pause": run({ pause_requested: true }),
  "POST /api/v1/runs/{id}/resume": run({ pause_requested: false }),
  // One that goes on: from the beginning, it is a request of its own (`api.ts`).
  "POST /api/v1/runs/{id}/retry": run({
    status: "queued",
    error_code: null,
    error_message: null,
    finished_at: null,
  }),
  // What a request was given (ADR-0098): only what is sent changes.
  "PATCH /api/v1/runs/{id}/limits": (s, w) => {
    const change: Item = {};
    if ("budget_micros" in w.input) change.budget_micros = w.input.budget_micros ?? null;
    if ("time_limit_min" in w.input) change.time_limit_min = w.input.time_limit_min ?? null;
    if (typeof w.input.research === "boolean") change.research = w.input.research ? "person" : "never";
    if (typeof w.input.fast === "boolean") change.fast = w.input.fast;
    // A quick answer and a deep research do not go together: the last one asked stays (ADR-0286).
    if (w.input.fast === true) change.research = null;
    if (w.input.research === true) change.fast = false;
    return run(change)(s, w);
  },
  "POST /api/v1/runs/{id}/conclude": run({ conclude: true }),

  // ── What only a real instance can do ───────────────────────────────────────
  // Their answer has the shape of a settings page, but the change happens outside of it.
  "PUT /api/v1/admin/apps/python": () => REFUSED,
  "PUT /api/v1/admin/embeddings": () => REFUSED,
  "DELETE /api/v1/voice/local/models/{id}": () => REFUSED,
};

/** Shows an event in every recorded week or day it falls in. */
function placeEvent(s: State, event: Item) {
  for (const k of s.keysOf(`${V1}/calendar/events`)) {
    const body = s.entries.get(k)?.body;
    if (!isItem(body) || !Array.isArray(body.occurrences)) continue;
    const query = new URLSearchParams(k.split("?")[1] ?? "");
    const others = items(body.occurrences).filter((o) => o.event_id !== event.id);
    const from = Date.parse(query.get("from") ?? "");
    const to = Date.parse(query.get("to") ?? "");
    const inside = Date.parse(text(event.start)) < to && Date.parse(text(event.end)) >= from;
    body.occurrences = inside
      ? [
          ...others,
          {
            ...s.make("CalendarOccurrence", event),
            event_id: event.id,
            recurring: event.rrule !== null,
            status: "confirmed",
            writable: true,
            ...(event.all_day === true
              ? { start_date: text(event.start).slice(0, 10), end_date: text(event.end).slice(0, 10) }
              : {}),
          },
        ]
      : others;
  }
}
