// A request in French, on purpose. cspell:ignore tâches semaine Renouveler passeport Allergique
import { describe, expect, it } from "vitest";
import openapi from "@bragnan/sdk/openapi.json";
import { DemoApi, key } from "./api";
import { Contract, type ApiDocument, type Item, type Schema } from "./contract";
import { EFFECTS } from "./effects";
import { daysSince, shiftDates } from "./dates";
import { blocks, pieces } from "./play";
import type { DemoAccount, RecordedRun } from "./types";

const document: ApiDocument = openapi;
const contract = new Contract(document);
const at = (path: string) => new URL(`http://demo.test${path}`);
const recorded = (body: unknown) => ({ status: 200, type: "application/json", body: JSON.stringify(body) });

const blank = (schema: string) => contract.blank(contract.schema(schema)) as Item;
const task = { ...blank("TaskRow"), id: "t1", title: "Renew the passport" };

const account: DemoAccount = {
  responses: {
    // The real shape of `/me` (crates/api/src/routes/me.rs): the person in `user`.
    "GET /api/v1/me": recorded({
      user: { id: "u1", display_name: "Alex Demo", first_name: "Alex", last_name: "Demo", locale: "en" },
      agent: { name: "Bragnan" },
      workspaces: [],
      instance_halted: false,
    }),
    "GET /api/v1/calendar/events?from=2026-04-20T00:00:00.000Z&to=2026-04-21T00:00:00.000Z": recorded({
      cut: false,
      occurrences: [{ event_id: "e1", title: "Dentist", start: "2026-04-20T09:00:00Z" }],
    }),
    "GET /api/v1/tasks?place=all&status=todo": recorded([task]),
    "GET /api/v1/memory/items?limit=50": recorded([
      { ...blank("MemoryItem"), id: "m1", content: "Allergic to cats" },
    ]),
    "GET /api/v1/models/uses": recorded([
      { ...blank("ModelUseDto"), use: "image", routes: [], current: null },
      { ...blank("ModelUseDto"), use: "video", routes: [], current: null },
    ]),
    "GET /api/v1/tools": recorded({
      halted: false,
      instance_halted: false,
      tools: [
        { ...blank("ToolDto"), name: "send_email", risk: "sensitive", effective: "ask", can_allow: true },
        { ...blank("ToolDto"), name: "read_file", risk: "low", effective: "allow", can_allow: true },
      ],
    }),
  },
};

const run: RecordedRun = {
  request: "Which tasks are due this week?",
  created: JSON.stringify({ run: { id: "r1", status: "queued" }, message: { id: "msg1", content: "x" } }),
  events: 'id: 1\nevent: run.status\ndata: {"payload":{"status":"succeeded"}}\n\n',
};

const make = (of: DemoAccount = account) =>
  new DemoApi(of, [run], "2026-04-20T10:00:00Z", {
    contract: document,
    unknownReply: () => "This is a demo.",
    now: Date.parse("2026-04-20T12:00:00Z"),
    uuid: (() => {
      let n = 0;
      return () => `new-${++n}`;
    })(),
  });

async function body(r: Response) {
  return r.status === 204 ? null : ((await r.json()) as unknown);
}

describe("reads", () => {
  it("keys sort the query", () => {
    expect(key("get", at("/api/v1/tasks?status=todo&place=all"))).toBe(
      "GET /api/v1/tasks?place=all&status=todo",
    );
  });

  it("answers from the recording, by query or by path", async () => {
    const api = make();
    expect(await body(api.handle("GET", at("/api/v1/tasks?status=todo&place=all"), null))).toEqual([task]);
    expect(await body(api.handle("GET", at("/api/v1/me?fresh=1"), null))).toMatchObject({
      user: { id: "u1" },
    });
    expect(api.handle("GET", at("/api/v1/vault/items"), null).status).toBe(404);
  });

  it("a recording older than a field of the API has it, empty", async () => {
    const tools = JSON.stringify({ halted: false, instance_halted: false, tools: [{ name: "x" }] });
    const api = new DemoApi(
      { responses: { "GET /api/v1/tools": { status: 200, type: "application/json", body: tools } } } as never,
      [],
      "2026-04-20T12:00:00Z",
      { contract: document, unknownReply: () => "This is a demo." },
    );
    const said = (await body(api.handle("GET", at("/api/v1/tools"), null))) as Item;
    expect(said).toMatchObject({ grants: [], free: false, tools: [{ name: "x", risk: "" }] });
  });

  it("a search answers what matches every word, not the whole list", async () => {
    const api = make();
    const found = async (q: string) =>
      ((await body(api.handle("GET", at(`/api/v1/tasks?q=${encodeURIComponent(q)}`), null))) as Item[]).map(
        (x) => x.id,
      );
    expect(await found("passport renew")).toEqual(["t1"]);
    expect(await found("passport garden")).toEqual([]);
  });

  it("a search looks at what people read, not at identifiers, checksums, times or types", async () => {
    const task = {
      id: "0198c0de-0000-7000-8000-000000000001",
      checksum: "ab".repeat(32),
      created_at: "2026-04-20T10:00:00.000000Z",
      mime: "text/markdown",
      title: "Plan 8000 steps",
    };
    const listed = { status: 200, type: "application/json", body: JSON.stringify([task]) };
    const api = new DemoApi(
      { responses: { "GET /api/v1/tasks": listed } } as never,
      [],
      "2026-04-20T12:00:00Z",
      { contract: document, unknownReply: () => "" },
    );
    const found = async (q: string) =>
      ((await body(api.handle("GET", at(`/api/v1/tasks?q=${q}`), null))) as Item[]).length;
    for (const q of ["0000", "abab", "2026", "markdown"]) expect(await found(q), q).toBe(0);
    expect(await found("8000")).toBe(1);
  });

  it("a day asked from another time zone is answered by the recording of that day", async () => {
    const api = make();
    // Midnight in Paris is 22:00 the day before in UTC.
    const paris = at("/api/v1/calendar/events?from=2026-04-19T22:00:00.000Z&to=2026-04-20T22:00:00.000Z");
    expect(await body(api.handle("GET", paris, null))).toMatchObject({ occurrences: [{ event_id: "e1" }] });
  });

  it("an unrecorded week far away is empty, never an error", async () => {
    const api = make();
    const later = at("/api/v1/calendar/events?from=2026-05-20T00:00:00.000Z&to=2026-05-21T00:00:00.000Z");
    const answer = api.handle("GET", later, null);
    expect(answer.status).toBe(200);
    expect(await body(answer)).toEqual({ cut: false, occurrences: [] });
    // Other parameters must still be the same question.
    const other = at(
      "/api/v1/calendar/events?from=2026-04-20T00:00:00.000Z&to=2026-04-21T00:00:00.000Z&account=x",
    );
    expect(api.handle("GET", other, null).status).toBe(404);
  });

  it("the dates in a recorded question move with those of its answer", async () => {
    const api = new DemoApi(account, [run], "2026-04-20T10:00:00Z", {
      contract: document,
      unknownReply: () => "This is a demo.",
      now: Date.parse("2026-05-01T12:00:00Z"),
    });
    const today = at("/api/v1/calendar/events?from=2026-05-01T00:00:00.000Z&to=2026-05-02T00:00:00.000Z");
    expect(await body(api.handle("GET", today, null))).toMatchObject({
      occurrences: [{ event_id: "e1", title: "Dentist", start: "2026-05-01T09:00:00.000Z" }],
    });
  });

  it("never dates what has already happened after the present", () => {
    // Recorded in the morning and opened the same evening: the nearest whole number of days is one.
    const recorded = "2026-04-20T06:00:00Z";
    const now = Date.parse("2026-04-20T19:00:00Z");
    const days = daysSince(recorded, now);
    expect(days).toBe(1);
    const passed = (now - Date.parse(recorded)) / 86_400_000;
    const moved = shiftDates(
      [
        { updated_at: "2026-04-20T01:00:00Z", due: "2026-04-22" },
        { updated_at: "2026-04-19T20:00:00Z", due: "2026-04-23" },
      ],
      days,
      passed,
    );
    expect(moved).toEqual([
      { updated_at: "2026-04-20T14:00:00.000Z", due: "2026-04-23" },
      { updated_at: "2026-04-20T09:00:00.000Z", due: "2026-04-24" },
    ]);
  });

  it("moves dates by the whole days since the recording", () => {
    expect(daysSince("2026-04-20T10:00:00Z", Date.parse("2026-05-01T09:00:00Z"))).toBe(11);
    expect(shiftDates({ due: "2026-04-22", at: "2026-04-20T08:30:00Z", n: 3, t: "text" }, 11)).toEqual({
      due: "2026-05-03",
      at: "2026-05-01T08:30:00.000Z",
      n: 3,
      t: "text",
    });
  });
});

describe("writes stay in memory", () => {
  it("a new item joins the lists of its collection, whole", async () => {
    const api = make();
    const created = api.handle("POST", at("/api/v1/memory/items"), JSON.stringify({ content: "Likes figs" }));
    expect(created.status).toBe(201);
    expect(await body(created)).toMatchObject({ outcome: "created", item: { content: "Likes figs" } });
    const list = await body(api.handle("GET", at("/api/v1/memory/items?limit=50"), null));
    expect(list).toHaveLength(2);

    api.handle("POST", at("/api/v1/tasks"), JSON.stringify({ title: "Buy figs", due: "2026-04-22" }));
    const tasks = (await body(api.handle("GET", at("/api/v1/tasks?place=all&status=todo"), null))) as Item[];
    // Every field the screens read is there, not only those that were typed.
    expect(tasks[0]).toMatchObject({ title: "Buy figs", due_at: "2026-04-22T00:00:00Z", label_ids: [] });
    // The closest day first when that is asked, whatever came last.
    api.handle("POST", at("/api/v1/tasks"), JSON.stringify({ title: "Water them", due: "2026-04-25" }));
    api.handle("POST", at("/api/v1/tasks"), JSON.stringify({ title: "Some day" }));
    const sorted = (await body(
      api.handle("GET", at("/api/v1/tasks?place=all&status=todo&sort=due"), null),
    )) as Item[];
    const days = sorted.map((task) => task.due_at).filter((day) => typeof day === "string");
    expect(days).toEqual([...days].sort());
    expect(sorted.at(-1)!.due_at).toBeNull();
  });

  it("opening what a notice is about reads that notice, and nothing is refused", async () => {
    const notice = (id: string, subject: Item) => ({ ...blank("Notification"), id, subject, read_at: null });
    const api = make({
      responses: {
        "GET /api/v1/notifications/count": recorded({
          unread: 2,
          pending_approvals: 0,
          pending_proposals: 0,
        }),
        "GET /api/v1/notifications?limit=50": recorded({
          items: [notice("n1", { kind: "task", id: "t1" }), notice("n2", {})],
          unread: 2,
          pending_approvals: 0,
          pending_proposals: 0,
        }),
      },
    });
    const seen = (subject: Item) =>
      api.handle("POST", at("/api/v1/notifications/seen"), JSON.stringify(subject));
    expect(await body(seen({ kind: "settings", id: "general" }))).toEqual({ updated: 0 });
    expect(await body(seen({ kind: "task", id: "t1" }))).toEqual({ updated: 1 });
    expect(await body(api.handle("GET", at("/api/v1/notifications/count"), null))).toMatchObject({
      unread: 1,
    });
  });

  it("providers take the order asked for, and the first that answers is the default", async () => {
    const provider = (id: string, more: Item) => ({
      ...blank("ProviderDto"),
      id,
      enabled: true,
      default_model: "m",
      is_default: false,
      ...more,
    });
    const api = make({
      responses: {
        "GET /api/v1/providers": recorded([
          provider("lent", { shared: true, is_default: true }),
          provider("a", { is_default: true }),
          provider("b", {}),
          provider("off", { enabled: false }),
        ]),
      },
    });
    const ids = JSON.stringify({ ids: ["off", "b", "a"] });
    expect(api.handle("PUT", at("/api/v1/providers/order"), ids).status).toBe(204);
    const now = (await body(api.handle("GET", at("/api/v1/providers"), null))) as Item[];
    expect(now.map((p) => [p.id, p.is_default])).toEqual([
      ["lent", true],
      ["off", false],
      ["b", true],
      ["a", false],
    ]);
  });

  it("a change shows in the item and in its lists; a removal too", async () => {
    const api = make();
    const list = () => body(api.handle("GET", at("/api/v1/tasks?place=all&status=todo"), null));
    api.handle("PATCH", at("/api/v1/tasks/t1"), JSON.stringify({ title: "Renew both passports" }));
    expect(await body(api.handle("GET", at("/api/v1/tasks/t1"), null))).toMatchObject({
      title: "Renew both passports",
    });
    expect(await list()).toMatchObject([{ title: "Renew both passports" }]);
    // A finished task leaves the list of those to do.
    api.handle("PATCH", at("/api/v1/tasks/t1"), JSON.stringify({ status: "done" }));
    expect(await list()).toEqual([]);
    api.handle("PATCH", at("/api/v1/tasks/t1"), JSON.stringify({ status: "todo" }));
    expect(api.handle("DELETE", at("/api/v1/tasks/t1"), null).status).toBe(204);
    expect(await list()).toEqual([]);
    expect(api.handle("GET", at("/api/v1/tasks/t1"), null).status).toBe(404);
  });

  it("a permission answers every tool, with the new rule", async () => {
    const api = make();
    const policy = at("/api/v1/tools/send_email/policy");
    const rule = async (method: string, decision?: string) => {
      const said = (await body(api.handle(method, policy, JSON.stringify({ decision })))) as {
        tools: Item[];
      };
      expect(said.tools).toHaveLength(2);
      return said.tools[0];
    };
    expect(await rule("PUT", "allow")).toMatchObject({ rule: "allow", effective: "allow" });
    expect(await rule("PUT", "deny")).toMatchObject({ rule: "deny", effective: "deny" });
    expect(await rule("DELETE")).toMatchObject({ rule: null, effective: "ask" });
  });

  it("a mode of autonomy applies, and one change by hand leaves it", async () => {
    const asks = { ask_pay: true, ask_reveal: true, ask_erase: true, ask_outside: true, ask_open: true };
    const careful = { admins: "careful", others: "careful", ...asks };
    const free = { ...careful, admins: "free", others: "free" };
    const features = { internet: false, browser: false, workshop: false };
    const api = make({
      responses: {
        ...account.responses,
        "GET /api/v1/admin/autonomy": recorded({
          settings: careful,
          mode: "careful",
          modes: [
            { mode: "careful", settings: careful, learning: "propose", opens_features: false },
            { mode: "free", settings: free, learning: "apply", opens_features: true },
          ],
          learning: "propose",
          learning_changeable: true,
          features,
        }),
        "GET /api/v1/admin/sandbox": recorded({ features, chosen: false }),
      },
    });
    const put = async (path: string, input: unknown) =>
      body(api.handle("PUT", at(`/api/v1/admin/autonomy${path}`), JSON.stringify(input)));
    const open = { internet: true, browser: true, workshop: true };
    expect(await put("/mode", { mode: "free", open_features: true })).toMatchObject({
      mode: "free",
      settings: free,
      learning: "apply",
      features: open,
    });
    expect(await body(api.handle("GET", at("/api/v1/admin/sandbox"), null))).toMatchObject({
      features: open,
      chosen: true,
    });
    expect(await put("", { ...free, ask_pay: false })).toMatchObject({
      mode: null,
      settings: { admins: "free", ask_pay: false },
    });
    expect(await put("", careful)).toMatchObject({ mode: "careful" });
  });

  it("a feature turned on in the list is on where its switch is", async () => {
    const feature = (id: string, fixed: string | null = null) => ({
      ...blank("InstanceFeature"),
      id,
      on: false,
      fixed,
    });
    const features = { internet: false, browser: false, app_builds: false, workshop: false };
    const api = make({
      responses: {
        "GET /api/v1/admin/features": recorded([
          feature("internet"),
          feature("browser"),
          feature("openai_api"),
          feature("web_search", "elsewhere"),
        ]),
        "GET /api/v1/admin/sandbox": recorded({ features, chosen: false }),
      },
    });
    const put = (id: string, on: boolean) =>
      api.handle("PUT", at(`/api/v1/admin/features/${id}`), JSON.stringify({ on }));
    const on = async (answer: ReturnType<typeof put>) =>
      ((await body(answer)) as { id: string; on: boolean }[]).filter((f) => f.on).map((f) => f.id);
    expect(await on(put("openai_api", true))).toEqual(["openai_api"]);
    // The browser goes with the internet access of programs.
    expect(await on(put("browser", true))).toEqual(["internet", "browser", "openai_api"]);
    expect(await body(api.handle("GET", at("/api/v1/admin/sandbox"), null))).toMatchObject({
      features: { internet: true, browser: true },
      chosen: true,
    });
    expect(await on(put("internet", false))).toEqual(["openai_api"]);
    expect((await put("web_search", true)).status).toBeGreaterThanOrEqual(400);
  });

  it("the models that create are kept, for their use only", async () => {
    const api = make();
    const chosen = { provider_id: "p1", model: "gpt-image-2" };
    const put = api.handle(
      "PUT",
      at("/api/v1/models/uses/image/routes"),
      JSON.stringify({ models: [chosen] }),
    );
    const expected = [
      { use: "image", current: chosen, routes: [{ ...chosen, position: 0, workspace_id: null }] },
      { use: "video", current: null, routes: [] },
    ];
    expect(await body(put)).toMatchObject(expected);
    expect(await body(api.handle("GET", at("/api/v1/models/uses"), null))).toMatchObject(expected);
  });

  it("what needs a real instance is refused, and said", async () => {
    const api = make();
    const refused: string[] = [];
    api.on((e) => e.kind === "refused" && refused.push(e.what));
    const r = api.handle("POST", at("/api/v1/me/tokens"), JSON.stringify({ name: "Phone", password: "x" }));
    expect(r.status).toBe(403);
    expect(await body(r)).toMatchObject({ code: "demo" });
    expect(refused).toEqual(["POST /api/v1/me/tokens"]);
  });

  it("a new language is announced to the page", () => {
    const api = make();
    const seen: string[] = [];
    api.on((e) => e.kind === "locale" && seen.push(e.locale));
    api.handle("PATCH", at("/api/v1/me"), JSON.stringify({ locale: "fr" }));
    expect(seen).toEqual(["fr"]);
  });

  it("what the person changes about themselves is theirs, in `user`", async () => {
    const api = make();
    const changed = await body(api.handle("PATCH", at("/api/v1/me"), JSON.stringify({ locale: "fr" })));
    // The answer is the whole `/me`, as the server's, so the settings read the new language.
    expect(changed).toMatchObject({ user: { id: "u1", locale: "fr" }, agent: { name: "Bragnan" } });
    expect(changed).not.toHaveProperty("locale");
    expect(await body(api.handle("GET", at("/api/v1/me"), null))).toMatchObject({ user: { locale: "fr" } });
  });

  it("a recording made before people had roles: who ran the instance is its owner", async () => {
    const roles = { owner: ["owners", "ask"], member: ["ask", "write"] };
    const role = async (admin: boolean) => {
      const key = "GET /api/v1/me";
      const me = account.responses[key]!;
      const said = JSON.parse(me.body) as { user: object };
      const body_ = JSON.stringify({ ...said, user: { ...said.user, is_instance_admin: admin } });
      const old = new DemoApi(
        { ...account, responses: { ...account.responses, [key]: { ...me, body: body_ } } },
        [run],
        "2026-04-20T10:00:00Z",
        { contract: document, unknownReply: () => "This is a demo.", roles },
      );
      return ((await body(old.handle("GET", at("/api/v1/me"), null))) as { role: unknown }).role;
    };
    expect(await role(true)).toMatchObject({ key: "owner", capabilities: roles.owner });
    expect(await role(false)).toMatchObject({ key: "member", capabilities: roles.member });
  });

  it("signing out and in", () => {
    const api = make();
    api.handle("POST", at("/api/v1/auth/logout"), null);
    expect(api.handle("GET", at("/api/v1/me"), null).status).toBe(401);
    api.handle("POST", at("/api/v1/auth/login"), JSON.stringify({ email: "a@b.c", password: "x" }));
    expect(api.handle("GET", at("/api/v1/me"), null).status).toBe(200);
  });
});

describe("the chat", () => {
  it("replays a recorded request", async () => {
    const api = make();
    const r = api.handle(
      "POST",
      at("/api/v1/runs"),
      JSON.stringify({ text: " which tasks are due this week? " }),
    );
    expect(await body(r)).toMatchObject({ run: { id: "r1" } });
    expect(api.stream(at("/api/v1/runs/r1/events/stream"))).toBe(run.events);
  });

  it("replays it when asked in another language, with the words that were sent", async () => {
    const api = new DemoApi(account, [run], "2026-04-20T10:00:00Z", {
      contract: document,
      unknownReply: () => "",
      recordedRequest: (t) => (t === "Mes tâches de la semaine ?" ? run.request : undefined),
    });
    const r = api.handle("POST", at("/api/v1/runs"), JSON.stringify({ text: "Mes tâches de la semaine ?" }));
    expect(await body(r)).toMatchObject({
      run: { id: "r1" },
      message: { content: "Mes tâches de la semaine ?" },
    });
  });

  it("speaks the page's language: its lists, its searches, its answers and its streams", async () => {
    const words: Record<string, string> = {
      "Renew the passport": "Renouveler le passeport",
      "Allergic to cats": "Allergique aux chats",
      Hello: "Bonjour",
    };
    const said = { seq: 1, payload: { role: "assistant", content: "Hello" } };
    const spoken = { ...run, events: `id: 1\nevent: message.created\ndata: ${JSON.stringify(said)}\n\n` };
    const api = new DemoApi(account, [spoken], "2026-04-20T10:00:00Z", {
      contract: document,
      unknownReply: () => "",
      shown: (t) => words[t] ?? t,
    });
    const tasks = at("/api/v1/tasks?place=all&status=todo");
    expect(await body(api.handle("GET", tasks, null))).toMatchObject([{ title: "Renouveler le passeport" }]);
    const found = async (q: string) =>
      (await body(api.handle("GET", at(`/api/v1/tasks?place=all&q=${q}`), null))) as unknown[];
    expect(await found("passeport")).toHaveLength(1);
    expect(await found("passport")).toHaveLength(0);
    const search = JSON.stringify({ query: "chats" });
    expect(await body(api.handle("POST", at("/api/v1/memory/search"), search))).toMatchObject({
      hits: [{ content: "Allergique aux chats" }],
    });
    // What a visitor wrote stays as they wrote it.
    const done = api.handle("PATCH", at("/api/v1/tasks/t1"), JSON.stringify({ title: "Mon passeport" }));
    expect(await body(done)).toMatchObject({ title: "Mon passeport" });
    api.handle("POST", at("/api/v1/runs"), JSON.stringify({ text: run.request }));
    expect(api.stream(at("/api/v1/runs/r1/events/stream"))).toContain("Bonjour");
  });

  it("answers any other request as a demo", async () => {
    const api = make();
    const r = (await body(
      api.handle("POST", at("/api/v1/runs"), JSON.stringify({ text: "Book a flight" })),
    )) as {
      run: { id: string };
      message: { content: string };
    };
    expect(r.message.content).toBe("Book a flight");
    const events = blocks(api.stream(at(`/api/v1/runs/${r.run.id}/events/stream`)) ?? "");
    expect(events.map((e) => e.type)).toEqual(["run.status", "message.created", "run.status"]);
    expect(JSON.parse(events[1]?.data ?? "{}")).toMatchObject({ payload: { content: "This is a demo." } });
  });

  it("an answer is typed a few words at a time", () => {
    const text = "Pack light, book the train early and check the passport dates.";
    expect(pieces(text).join("")).toBe(text);
    expect(pieces(text).length).toBeGreaterThan(1);
  });
});

// The app keeps the answer of a write as the server's, and the screens read every field of it: an
// answer of another shape is a page that does not load.
describe("every write of the API", () => {
  const WRITES = ["POST", "PUT", "PATCH", "DELETE"];
  const ID = "0198c0de-0000-7000-8000-000000000001";
  const OTHER = "0198c0de-0000-7000-8000-00000000000f";
  const fill = (template: string) => template.replace(/\{\w+\}/g, ID);
  const kind = (schema: Schema) => schema.$ref?.split("/").pop() ?? "";

  /** The kinds of object a write is about: its own, and those of the collection it is in. */
  const about = (name: string): Set<string> => {
    const op = contract.find(name.split(" ")[0]!, fill(name.split(" ")[1]!))!;
    const kinds = new Set(op.answer ? [kind(op.answer)] : []);
    const parts = op.template.split("/");
    const at = parts.findIndex((p) => p.startsWith("{"));
    const thing = (at < 0 ? parts : parts.slice(0, at + 1)).join("/");
    for (const template of [thing, thing.replace(/\/\{\w+\}$/, "")]) {
      const read = contract.find("GET", fill(template))?.answer;
      if (!read) continue;
      for (const s of [read, ...Object.values(contract.fields(read).properties)]) {
        kinds.add(kind(contract.element(s) ?? s));
      }
    }
    return kinds;
  };

  /** One object of every kind, and the one the write names for the kinds it is about. */
  const sample = (schema: Schema, named: Set<string> | null): unknown => {
    const value = contract.blank(schema);
    if (Array.isArray(value)) {
      const of = contract.element(schema);
      return of ? [sample(of, named)] : [];
    }
    if (typeof value !== "object" || value === null) return value;
    const { properties } = contract.fields(schema);
    const item = value as Item;
    const id = named === null || named.has(kind(schema)) ? ID : OTHER;
    for (const [k, p] of Object.entries(properties)) {
      if (typeof item[k] === "object" && item[k] !== null) item[k] = sample(p, named);
      else if (typeof item[k] !== "string" || !/(^|_)id$|^name$|^profile$|^checksum$/.test(k)) continue;
      // A name from a fixed list stays one of them.
      else if (contract.problem(p, id) === null) item[k] = id;
    }
    return item;
  };

  const everything = (named: Set<string>): DemoAccount => ({
    responses: Object.fromEntries(
      contract.names(["GET"]).flatMap((name) => {
        const op = contract.find("GET", fill(name.slice(4)));
        return op?.answer ? [[`GET ${fill(op.template)}`, recorded(sample(op.answer, named))]] : [];
      }),
    ),
  });

  /** What a person could send: each field the request knows, filled. */
  const typed = (name: string): Item => {
    const [method, template] = name.split(" ") as [string, string];
    const documented = document.paths[template]?.[method.toLowerCase()] as {
      requestBody?: { content?: Record<string, { schema?: Schema }> };
    };
    const schema = documented.requestBody?.content?.["application/json"]?.schema;
    const value = schema ? sample(schema, null) : {};
    return (Array.isArray(value) ? {} : value) as Item;
  };

  // Tables, pages, their data, homes, the shared space and the texts kept up to date are no recording: tables.test.ts, pages.test.ts,
  // values.test.ts, spaces.test.ts, kept.test.ts and home.test.ts write to those they made.
  const RECORDED = contract
    .names(WRITES)
    .filter(
      (name) =>
        !/\/api\/v1\/(tables|pages|values|homes|kept-texts|shared\/page|threads|workspaces\/\{id\}\/automations)/.test(
          name,
        ),
    );

  it.each(RECORDED)("%s answers what it promises, or is refused", async (name) => {
    const api = make(everything(about(name)));
    const [method, template] = name.split(" ") as [string, string];
    const answer = api.handle(method, at(fill(template)), JSON.stringify(typed(name)));
    const op = contract.find(method, fill(template))!;
    if (answer.status === 403) {
      expect(await body(answer)).toMatchObject({ code: "demo" });
    } else if (!op.answer) {
      expect(answer.status).toBe(op.status);
    } else {
      expect(contract.problem(op.answer, await body(answer))).toBeNull();
    }
    // And what the screens read next is still what the API promises.
    for (const read of contract.names(["GET"]).filter((n) => n.startsWith("GET /api/"))) {
      const path = fill(read.slice(4));
      const asked = contract.find("GET", path);
      const next = asked?.answer ? api.handle("GET", at(path), null) : null;
      if (next?.status !== 200 || !asked?.answer) continue;
      expect(contract.problem(asked.answer, await body(next)), read).toBeNull();
    }
  });

  it("knows only writes the API has", () => {
    const names = new Set(contract.names(WRITES));
    expect(Object.keys(EFFECTS).filter((name) => !names.has(name))).toEqual([]);
  });
});
