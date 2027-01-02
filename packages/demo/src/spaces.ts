// The shared space of the demo (ADR-0271): what its members said to Bragnan together, and what a visitor adds while the page is
// open. Its words are written here in English and shown in the language of the page (packages/i18n/messages/demo, `spaces`).

import { isItem, type Item } from "./contract";
import { ELIAS, HOUSE, NORA, Refused } from "./pages";
import type { State } from "./state";

const V1 = "/api/v1";
const AUTOMATIONS = /^\/api\/v1\/workspaces\/([^/]+)\/automations(?:\/([^/]+)\/(pause|told|in-brief))?$/;
const SPACES = `${V1}/workspaces`;
const LIST = /^\/api\/v1\/workspaces\/([^/]+)\/threads$/;
const ONE = /^\/api\/v1\/threads\/([^/]+)(\/mark)?$/;
const INVITATIONS = `${V1}/invitations`;
const MINUTE = 60_000;
const DAY = 24 * 60;
/** How long an answer of the demo takes to be written. */
const ANSWERED_IN = 2_500;
const TITLE = 120;

/** Who asked, minutes ago, what, and the answer. */
type Line = [who: string, ago: number, asked: string, answer: string, files?: string[]];

const MENU = "The menu of the week";

const ROOF: Line[] = [
  [
    NORA.name,
    190,
    "Which quote for the roof is the best one?",
    "**The second one**, for three reasons:\n\n- it includes the gutters, which the first one adds later;\n- it takes the old tiles away;\n- the work begins in two weeks, not in six.\n\nIt costs 400 euros more than the first one.",
    ["quotes-roof.pdf"],
  ],
  [
    "Alex",
    150,
    "Put the visit of the roofer in our tasks, for the three of us.",
    "Done: **Visit for the roof** is in the tasks of this space. Whoever is at home that day can take it.",
  ],
  [
    ELIAS.name,
    12,
    "What is left to do before they come?",
    "Two things are left in the tasks of the space:\n\n1. Clear the attic, under the old skylight.\n2. Ask the neighbours if the ladder can stand in their garden.",
  ],
];
const GARDEN: Line[] = [
  [
    ELIAS.name,
    1_700,
    "Who waters the garden this summer?",
    "Nobody is named yet for the last two weeks of August. The table **Garden** of this space has the other weeks.",
  ],
];

const MEALS: Line[] = [
  [
    "Alex",
    3_000,
    "Propose five dinners for the week, with what is in season, and the list of what to buy.",
    "1. **Monday**: leek and potato soup\n2. **Tuesday**: pasta with peas and mint\n3. **Wednesday**: roast chicken, new carrots\n4. **Thursday**: spinach omelette\n5. **Friday**: baked fish, asparagus\n\nThe list of what to buy is in the tasks of this space.",
  ],
];

/** Who has an account on the server of the demo and is not in the space yet: name, drawn face. */
const ACCOUNTS: [id: string, name: string, drawn: string][] = [
  ["0198c0de-0000-7000-8000-0000000000a1", "Grace Martin", "f4"],
  ["0198c0de-0000-7000-8000-0000000000a2", "Leo Fontaine", "m1"],
  ["0198c0de-0000-7000-8000-0000000000a3", "Maya Stone", "f1"],
  ["0198c0de-0000-7000-8000-0000000000a4", "Omar Haddad", "m4"],
  ["0198c0de-0000-7000-8000-0000000000a5", "Sofia Rossi", "f3"],
];

const time = (iso: unknown) => Date.parse(String(iso));

export class DemoSpaces {
  private threads: Item[] = [];
  private automations: Item[] = [];
  private readonly said = new Map<string, Item[]>();
  private space = "";

  constructor(private readonly state: State) {}

  private get now(): number {
    return time(this.state.now());
  }

  /** The space of the account that has a past, with what was said in it. */
  fill() {
    const me = this.state.object(`${V1}/me`);
    if (!me || !Array.isArray(me.workspaces)) return;
    if (Array.isArray(me.features) && !me.features.includes("space_threads"))
      me.features.push("space_threads");
    const own = (me.workspaces as unknown[])[0];
    const space: Item = {
      ...(isItem(own) ? own : {}),
      id: HOUSE.workspace_id,
      kind: "family",
      name: HOUSE.name,
      role: "owner",
      default_name: false,
      icon: { symbol: "home", color: "teal", picture_url: null },
    };
    me.workspaces.push(space);
    this.space = String(space.id);
    // Nothing is set for it yet: no instructions, and any model may be chosen.
    const at = `${V1}/workspaces/${this.space}`;
    this.state.put(`${at}/guidance`, this.state.make("GuidanceView", { can_change: true }));
    this.state.put(
      `${at}/model-choice`,
      this.state.make("WorkspaceModelChoiceDto", { can_manage: true, choice: { mode: "all", models: [] } }),
    );
    this.state.put(`${at}/knowledge`, this.state.make("KnowledgeBase", { access: "manage", documents: [] }));
    this.state.put(INVITATIONS, []);
    this.begin("The roof", ROOF, { unread: true, told: true });
    this.begin("The garden in August", GARDEN);
    const answers = this.begin(MENU, MEALS, { automatic: true, told: true });
    this.said.get(String(answers.id))!.forEach((s) => (s.automation = MENU));
    this.automations.push(
      this.comes(MENU, "Alex", "0 7 * * 1", {
        thread_id: answers.id,
        last_run_at: this.ago(3_000),
        in_brief: "told",
      }),
    );
    this.automations.push(this.comes("Bins to take out", NORA.name, "0 20 * * 2", { in_brief: "after" }));
  }

  private ago(minutes: number): string {
    return new Date(this.now - minutes * MINUTE).toISOString();
  }

  private comes(name: string, who: string, schedule: string, more: Item = {}): Item {
    return {
      id: this.state.id(),
      name,
      who,
      mine: who === "Alex",
      trigger: "schedule",
      schedule_kind: "cron",
      schedule,
      timezone: "UTC",
      run_at: null,
      event_kind: null,
      status: "active",
      next_run_at: null,
      last_run_at: null,
      thread_id: null,
      told: true,
      ...more,
    };
  }

  private begin(title: string, lines: Line[], more: Item = {}): Item {
    const thread = this.state.make("SpaceThread", {
      workspace_id: this.space,
      title,
      unread: false,
      told: false,
      automatic: false,
      writes: true,
      deletes: true,
      ...more,
    });
    this.threads.push(thread);
    this.said.set(
      String(thread.id),
      lines.map(([who, ago, asked, answer, files = []]) => ({
        run_id: this.state.id(),
        user_id: who === "Alex" ? this.me() : this.other(who),
        who,
        mine: who === "Alex",
        automation: null,
        asked,
        asked_at: this.ago(ago),
        status: "succeeded",
        answer,
        answered_at: this.ago(ago - 1),
        files,
      })),
    );
    return thread;
  }

  private other(who: string): string {
    return (who === NORA.name ? NORA : ELIAS).user_id;
  }

  private members(): Item[] {
    const { id, display_name, email, avatar } = this.user();
    const noPicture = { drawn: null, picture_url: null };
    const more = { joined_at: this.ago(400_000) };
    return [
      { user_id: id, display_name, email, role: "owner", avatar: avatar ?? noPicture, ...more },
      {
        user_id: NORA.user_id,
        display_name: NORA.name,
        email: "nora@example.com",
        role: "admin",
        avatar: { drawn: "f2", picture_url: null },
        ...more,
      },
      {
        user_id: ELIAS.user_id,
        display_name: ELIAS.name,
        email: "elias@example.com",
        role: "member",
        avatar: { drawn: "m3", picture_url: null },
        ...more,
      },
    ];
  }

  /** The invitations that wait, those of the recording aside. */
  private sent(): Item[] {
    const sent = this.state.entries.get(`GET ${INVITATIONS}`)?.body;
    return (Array.isArray(sent) ? (sent as unknown[]) : []).filter(isItem);
  }

  /** Who can be invited into the space, by name. */
  private findable(asked: URLSearchParams): Item[] {
    const q = (asked.get("q") ?? "").trim().toLowerCase();
    const sent = this.sent();
    return ACCOUNTS.filter(([, name]) => name.toLowerCase().includes(q)).map(([id, display_name, drawn]) => ({
      id,
      display_name,
      avatar: { drawn, picture_url: null },
      invited: sent.some((i) => i.invitee_id === id),
    }));
  }

  private invite(input: Item): Item | Refused {
    const one = ACCOUNTS.find(([id]) => id === input.user_id);
    if (!one || this.sent().some((i) => i.invitee_id === one[0])) return new Refused("user_id", "invalid");
    const made = this.state.make("Invitation", {
      invitee_id: one[0],
      invitee_name: one[1],
      workspace_id: this.space,
      workspace_name: HOUSE.name,
      role: input.role ?? "member",
      invited_by_name: this.user().display_name,
      expires_at: this.ago(-7 * DAY),
    });
    this.state.file(INVITATIONS, made);
    return made;
  }

  private user(): Item {
    const user = this.state.object(`${V1}/me`)?.user;
    return isItem(user) ? user : {};
  }

  private me(): string {
    return String(this.user().id ?? "");
  }

  /** As the list gives it: what depends on what was said in it is worked out then. */
  private shown(thread: Item): Item {
    const said = this.lines(thread);
    const last = said.at(-1);
    return {
      ...thread,
      created_at: said[0]?.asked_at ?? thread.created_at,
      updated_at: last?.answered_at ?? last?.asked_at ?? thread.updated_at,
      people: [...new Set(said.map((s) => s.who))],
      last: last?.asked ?? null,
    };
  }

  /** What was said, an answer of the demo once it had the time to be written. */
  private lines(thread: Item): Item[] {
    return (this.said.get(String(thread.id)) ?? []).map(({ later, ...s }) => {
      const at = time(s.asked_at) + ANSWERED_IN;
      if (later === undefined || this.now < at) return s;
      return { ...s, status: "succeeded", answer: later, answered_at: new Date(at).toISOString() };
    });
  }

  /** The conversations that changed since the page looked: a word of what is in them. */
  signature(): string {
    return JSON.stringify([this.threads.map((t) => this.shown(t)), this.automations]);
  }

  /** What a visitor asks for everybody: the thread it is in, or why it cannot be. */
  ask(run: Item, input: Item, answer: string): string | Refused | null {
    if (input.shared !== true && typeof input.thread_id !== "string") return null;
    const asked = typeof input.text === "string" ? input.text.trim() : "";
    const thread =
      this.threads.find((t) => t.id === input.thread_id) ??
      (input.shared === true && input.workspace_id === this.space
        ? this.begin([...asked].slice(0, TITLE).join(""), [])
        : undefined);
    if (!thread) return new Refused("thread_id", "invalid");
    this.said.get(String(thread.id))!.push({
      run_id: run.id,
      user_id: this.me(),
      who: String(this.user().display_name ?? ""),
      mine: true,
      automation: null,
      asked,
      asked_at: this.state.now(),
      status: "running",
      answer: null,
      answered_at: null,
      files: [],
      later: answer,
    });
    return String(thread.id);
  }

  /** Whether a request is answered here: the conversations and the automations of the spaces, and who is in the shared one. */
  has(method: string, path: string): boolean {
    if (/\/threads(\/|$)/.test(path) || AUTOMATIONS.test(path)) return true;
    if (this.space !== "" && path === `${V1}/workspaces/${this.space}/invitations`) return true;
    if (method !== "GET") return false;
    if (this.space !== "" && path === `${V1}/workspaces/${this.space}/findable`) return true;
    return path === SPACES || (this.space !== "" && path === `${V1}/workspaces/${this.space}/members`);
  }

  /** The first spaces of the person, or those with these words in their name. */
  private found(asked: URLSearchParams): unknown[] {
    const all = this.state.object(`${V1}/me`)?.workspaces;
    const q = (asked.get("q") ?? "").trim().toLowerCase();
    return (Array.isArray(all) ? (all as unknown[]) : [])
      .filter((w) => isItem(w) && String(w.name).toLowerCase().includes(q))
      .slice(0, Number(asked.get("limit") ?? 5));
  }

  /** Answers a request about them; `undefined` when there is no such thing, `null` when it is about something else. */
  answer(method: string, url: URL, input: Item): unknown {
    if (method === "GET" && url.pathname === SPACES) return this.found(url.searchParams);
    if (method === "GET" && url.pathname === `${V1}/workspaces/${this.space}/members`) return this.members();
    if (url.pathname === `${V1}/workspaces/${this.space}/findable`) return this.findable(url.searchParams);
    if (url.pathname === `${V1}/workspaces/${this.space}/invitations`) return this.invite(input);
    const automations = AUTOMATIONS.exec(url.pathname);
    if (automations) {
      if (automations[1] !== this.space) return automations[2] ? undefined : [];
      if (!automations[2]) return this.automations;
      const one = this.automations.find((a) => a.id === automations[2]);
      if (!one) return undefined;
      if (automations[3] === "told") {
        one.told = input.told === true;
        const answers = this.threads.find((t) => t.id === one.thread_id);
        if (answers) answers.told = one.told;
        if (one.in_brief === "told" && !one.told) one.in_brief = "apart";
      } else if (automations[3] === "in-brief") {
        one.in_brief = input.in_brief === false ? "apart" : "told";
        if (one.in_brief === "told") one.told = true;
      } else one.status = "paused";
      return {};
    }
    const list = LIST.exec(url.pathname);
    if (list)
      return this.threads
        .filter((t) => t.workspace_id === list[1])
        .map((t) => this.shown(t))
        .sort((a, b) => time(b.updated_at) - time(a.updated_at));
    const one = ONE.exec(url.pathname);
    if (!one) return null;
    const thread = this.threads.find((t) => t.id === one[1]);
    if (!thread) return undefined;
    if (method === "GET") {
      const before = url.searchParams.get("before");
      return { thread: this.shown(thread), said: before ? [] : this.lines(thread), more: false };
    }
    if (method === "DELETE") {
      this.threads = this.threads.filter((t) => t !== thread);
      return {};
    }
    if (method === "PATCH") {
      const title = typeof input.title === "string" ? input.title.trim() : "";
      if (!title) return new Refused("title", "required");
      thread.title = title;
    }
    if (one[2]) {
      if (input.seen === true) thread.unread = false;
      if (typeof input.told === "boolean") {
        thread.told = input.told;
        for (const a of this.automations) if (a.thread_id === thread.id) a.told = input.told;
      }
    }
    return this.shown(thread);
  }
}
