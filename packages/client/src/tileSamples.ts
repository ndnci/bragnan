// What a widget would show, before it is on a page (ADR-0298): the same small, fictional life for the web and the phone. Each of
// them gives it to its real widgets in the place of what the server says, so that an example never looks like something else.

import type { Schemas } from "@bragnan/sdk";
import type { Home, HomeDevice } from "./home";
import type { KeptText } from "./kept";
import { addDays } from "./calendar";
import { USUAL_SYMBOL, type Mark, type TileConfig, type TileKind } from "./pages";
import type { SceneView } from "./views";

/** The words of the examples: `pages.samples` has them in each language. */
export const SAMPLE_WORDS = [
  "account",
  "amount",
  "answer",
  "atHome",
  "backHome",
  "bank",
  "booksDue",
  "breathe",
  "brief",
  "budget",
  "call",
  "cinema",
  "coffee",
  "day",
  "dentist",
  "electricity",
  "evening",
  "expenses",
  "fewer",
  "food",
  "frontDoor",
  "goal",
  "guests",
  "heating",
  "home",
  "invoice",
  "invoices",
  "itinerary",
  "keys",
  "kind",
  "lamp",
  "leaving",
  "leisure",
  "library",
  "lunch",
  "market",
  "meeting",
  "morning",
  "newsHall",
  "newsPaths",
  "newsSite",
  "newsSundays",
  "oldTown",
  "oneMore",
  "outside",
  "park",
  "photos",
  "planDay",
  "planTrip",
  "plants",
  "reading",
  "restaurant",
  "savings",
  "shutter",
  "shutters",
  "siteText",
  "siteTitle",
  "song",
  "sumUp",
  "sundayPhotos",
  "swimming",
  "train",
  "trainTicket",
  "travel",
  "trip",
  "weekend",
  "what",
  "written",
] as const;
export type SampleWord = (typeof SAMPLE_WORDS)[number];

export interface TileSample {
  title?: string;
  config: TileConfig;
  marks?: Mark[];
}

/** One widget of each kind, and all that the widgets read from the server. */
export interface Samples {
  tiles: Record<TileKind, TileSample>;
  habits: Schemas["PageHabits"];
  values: Schemas["PageValue"][];
  table: Schemas["DataTableDetail"];
  rows: Schemas["TablePage"];
  summary: Schemas["TableSummary"];
  calendars: Schemas["CalendarAccounts"];
  events: Schemas["CalendarRange"];
  tasks: Schemas["TaskRow"][];
  inbox: Schemas["InboxCount"];
  subjects: Schemas["Subject"][];
  automations: Schemas["Automation"][];
  requests: Schemas["RecentRequest"][];
  brief: Schemas["MyMorningBrief"];
  kept: { text: KeptText; currency: string };
  home: Home;
  news: Schemas["News"];
  threads: Schemas["SpaceThread"][];
  mail: Schemas["UnreadMail"];
  reminders: Schemas["PersonalReminder"][];
  birthdays: (Schemas["PersonRow"] & { age?: number | null; next_birthday?: string | null })[];
  goals: Schemas["Goals"];
  usage: Schemas["UsageDayDto"][];
  budgets: Schemas["BudgetsDto"];
  health: Schemas["HealthDataOverview"];
  healthDays: Schemas["HealthDay"][];
  bank: Schemas["BankOverview"];
  server: Schemas["ServerUse"];
  checks: Schemas["HealthReport"];
  rates: Schemas["CurrencyRates"];
  weather: Schemas["Weather"];
  folders: Schemas["Folder"][];
  files: Schemas["FileEntry"][];
  listing: Schemas["FolderListing"];
  scene: SceneView;
}

/** What every example is called by: nothing on a server has such an id. */
export const SAMPLE = "sample";
/** The photos that come with Bragnan (`contracts/backgrounds.json`) that stand for somebody's own. */
export const SAMPLE_PHOTOS = ["lisbon", "sea", "tulips", "coffee", "forest", "balloon"] as const;

const GIB = 1024 ** 3;
const two = (n: number) => String(n).padStart(2, "0");

export function samplesOf(word: (key: SampleWord) => string, now: Date, zone: string): Samples {
  const today = `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
  const day = (from: number) => addDays(today, from);
  const at = (from: number, hours: number, minutes = 0) =>
    new Date(now.getFullYear(), now.getMonth(), now.getDate() + from, hours, minutes).toISOString();
  const ago = (hours: number) => new Date(now.getTime() - hours * 3_600_000).toISOString();
  const id = (what: string | number) => `${SAMPLE}-${what}`;
  const made = ago(50);

  const value = (
    name: string,
    kind: Schemas["PageValueKind"],
    label: string,
    worth: unknown,
    shape: Partial<Schemas["PageValueShape"]> = {},
  ): Schemas["PageValue"] => ({
    id: id(name),
    name,
    kind,
    label,
    value: worth,
    shape: { choices: [], min: null, max: null, step: null, unit: null, ...shape },
    access: "own",
    everywhere: false,
    pages: [SAMPLE],
    used_on: [],
    updated_at: made,
  });

  const KINDS = [
    { id: "home", name: word("home"), color: "blue" },
    { id: "food", name: word("food"), color: "green" },
    { id: "travel", name: word("travel"), color: "violet" },
    { id: "leisure", name: word("leisure"), color: "orange" },
  ];
  const spent: [string, string, number, number][] = [
    [word("market"), "food", 46, 0],
    [word("trainTicket"), "travel", 38, -1],
    [word("electricity"), "home", 72, -3],
    [word("cinema"), "leisure", 24, -4],
    [word("restaurant"), "food", 31, -6],
  ];
  const field = (
    key: string,
    name: string,
    kind: Schemas["TableFieldKind"],
    position: number,
    options: Schemas["TableFieldOptions"] = {},
  ): Schemas["TableField"] => ({
    id: id(key),
    key,
    name,
    kind,
    options,
    position,
    required: false,
    unique: false,
    table_id: SAMPLE,
  });
  const sum = (kind?: string) =>
    spent.filter(([, k]) => !kind || k === kind).reduce((total, [, , amount]) => total + amount, 0);

  const event = (
    title: string,
    from: number,
    hours: number | null,
    lasts = 1,
  ): Schemas["CalendarOccurrence"] => ({
    event_id: id(title),
    calendar_id: SAMPLE,
    title,
    all_day: hours === null,
    start: hours === null ? `${day(from)}T00:00:00Z` : at(from, hours),
    end: hours === null ? `${day(from + lasts)}T00:00:00Z` : at(from, hours + lasts),
    ...(hours === null && { start_date: day(from), end_date: day(from + lasts) }),
    recurring: false,
    status: "confirmed",
    writable: false,
  });

  const task = (title: string, from: number, priority = 0, done = 0, parts = 0): Schemas["TaskRow"] => ({
    id: id(title),
    title,
    status: "todo",
    due_at: at(from, 12),
    due_has_time: false,
    priority,
    subtasks_done: done,
    subtasks_total: parts,
    progress: 0,
    position: 0,
    label_ids: [],
    links: 0,
    assignee_agent: false,
    blocked: false,
    can_edit: true,
    created_by_agent: false,
    has_reminder: false,
    needs_review: false,
    created_at: made,
    updated_at: made,
    workspace_id: SAMPLE,
  });

  const subject = (name: string, unread: number, hours: number): Schemas["Subject"] => ({
    id: id(name),
    // Under its own name: the others are called by what they are about.
    key: `automation:${id(name)}`,
    automation_id: id(name),
    name,
    delivery: "immediate",
    digest_hour: 8,
    last_at: ago(hours),
    total: unread,
    unread,
  });

  const automation = (name: string, hours: number): Schemas["Automation"] => ({
    id: id(name),
    name,
    action: "agent_run",
    action_config: {},
    catch_up: "latest",
    concurrency: "skip",
    counts: { done: 12, failed: 0, stopped: 0 },
    created_at: made,
    updated_at: made,
    created_by_agent: false,
    event_filter: {},
    gave_up: false,
    max_attempts: 3,
    next_run_at: ago(-hours),
    purpose: "",
    script_always: false,
    script_pending: false,
    spent_micros: 0,
    starts_at: made,
    status: "active",
    timezone: zone,
    trigger: "schedule",
    workspace_id: SAMPLE,
  });

  const request = (question: string, hours: number): Schemas["RecentRequest"] => ({
    run_id: id(question),
    conversation_id: SAMPLE,
    question,
    created_at: ago(hours),
    status: "completed",
  });

  const thread = (
    title: string,
    people: string[],
    hours: number,
    unread = false,
  ): Schemas["SpaceThread"] => ({
    id: id(title),
    workspace_id: SAMPLE,
    title,
    people,
    unread,
    created_at: made,
    updated_at: ago(hours),
    automatic: false,
    deletes: false,
    told: false,
    writes: true,
  });

  const reminder = (
    text: string,
    from: number,
    hours: number,
    repeat: Schemas["ReminderRepeat"],
  ): Schemas["PersonalReminder"] => ({
    id: id(text),
    text,
    next_at: at(from, hours),
    repeat,
    timezone: zone,
    created_at: made,
    created_by_agent: false,
  });

  const person = (name: string, from: number, age: number): Samples["birthdays"][number] => ({
    entity_id: id(name),
    name,
    next_birthday: day(from),
    age,
    aliases: [],
    field_status: {},
    is_self: false,
    mentions: 0,
    owned: true,
    remind_birthday: true,
    updated_at: made,
  });

  const goal = (text: string, turns: number, state: Schemas["GoalState"]): Schemas["Goal"] => ({
    id: id(text),
    goal: text,
    turns,
    max_turns: 10,
    state,
    done: [],
    created_at: made,
  });

  const used = (from: number, cost: number): Schemas["UsageDayDto"] => ({
    day: day(from),
    model: SAMPLE,
    cost_micros: cost * 10_000,
    calls: 4,
    tokens_in: 0,
    tokens_out: 0,
    cached_tokens: 0,
    reasoning_tokens: 0,
    estimated_calls: 0,
    unpriced_calls: 0,
  });
  const budget = (period: string, spentMicros: number, limit: number): Schemas["BudgetDto"] => ({
    id: id(period),
    period,
    period_start: made,
    scope: "user",
    spent_micros: spentMicros * 10_000,
    limit_micros: limit * 10_000,
    spent_tokens: 0,
    alert_percent: 80,
    applies_to_you: true,
    editable: false,
    hard_stop: true,
    set_by_admin: false,
  });

  const account = (name: string, balance: string): Schemas["BankAccount"] => ({
    id: id(name),
    name,
    bank: word("bank"),
    balance,
    balance_on: today,
    currency: "EUR",
    lines: 0,
    source_id: SAMPLE,
  });

  const folder = (name: string, items: number): Schemas["Folder"] => ({
    id: id(name),
    name,
    items,
    can_edit: false,
    favorite: false,
    created_at: made,
    updated_at: made,
    workspace_id: SAMPLE,
  });
  const file = (name: string, mime: string, size: number, hours: number): Schemas["FileEntry"] => ({
    id: id(name),
    name,
    mime,
    size,
    can_edit: false,
    favorite: false,
    created_at: ago(hours),
    updated_at: ago(hours),
    current_version: 1,
    versions: 1,
    provenance: {},
    scan_status: "clean",
    sha256: "",
    tags: [],
    workspace_id: SAMPLE,
  });
  const folders = [folder(word("invoices"), 12), folder(word("photos"), 48), folder(word("travel"), 7)];
  const files = [
    file(`${word("itinerary")}.pdf`, "application/pdf", 184_000, 2),
    file(
      `${word("expenses")}.xlsx`,
      "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
      42_000,
      20,
    ),
    file(`${word("song")}.mp3`, "audio/mpeg", 5_400_000, 31),
    file(`${word("leaving")}.md`, "text/markdown", 1_300, 46),
  ];

  const items = [word("plants"), word("shutters"), word("keys")].map((text, i) => ({ id: `${i}`, text }));
  const device = (
    id: string,
    kind: HomeDevice["kind"],
    name: string,
    more: Partial<HomeDevice>,
  ): HomeDevice => ({
    id,
    kind,
    name,
    state: "off",
    code: false,
    can: [],
    hidden: false,
    ...more,
  });
  const devices: HomeDevice[] = [
    device("light.lamp", "light", word("lamp"), { state: "on", level: 60, can: ["on", "off", "level"] }),
    device("climate.heating", "climate", word("heating"), {
      state: "heat",
      current: 19.5,
      target: 20,
      unit: "°C",
      can: ["temperature"],
    }),
    device("cover.shutter", "cover", word("shutter"), {
      state: "open",
      class: "shutter",
      can: ["open", "close", "stop"],
    }),
    device("lock.door", "lock", word("frontDoor"), { state: "locked", can: ["lock", "unlock"] }),
    device("sensor.garden", "sensor", word("outside"), { state: "12.4", unit: "°C", class: "temperature" }),
    device("scene.evening", "scene", word("evening"), { state: "unknown", can: ["run"] }),
  ];
  const tiles: Record<TileKind, TileSample> = {
    answer: { config: { text: word("answer") } },
    note: { config: { text: `**${word("leaving")}**\n\n${items.map((i) => `- ${i.text}`).join("\n")}` } },
    table: { config: { table_id: SAMPLE } },
    chart: {
      config: {
        table_id: SAMPLE,
        chart: "donut",
        group_by: "kind",
        measure: { field: "amount", measure: "sum" },
      },
    },
    form: { title: word("expenses"), config: { table_id: SAMPLE } },
    values: {
      config: {
        values: ["guests", "budget", "outside"],
        gauges: [{ value: "budget", most: 300 }],
      },
    },
    map: {
      config: {
        places: [
          { name: "Porto", lat: 41.1496, lon: -8.611 },
          { name: "Madrid", lat: 40.4168, lon: -3.7038 },
          { name: "Paris", lat: 48.8566, lon: 2.3522 },
        ],
      },
    },
    timeline: {
      title: word("trip"),
      config: {
        steps: [
          { day: day(2), time: "09:15", text: word("train") },
          { day: day(2), time: "15:00", text: word("oldTown") },
          { day: day(3), text: word("market") },
          { day: day(4), time: "18:40", text: word("backHome") },
        ],
      },
    },
    checklist: { title: word("leaving"), config: { items }, marks: [{ item: "0" }] },
    poll: {
      config: {
        text: word("lunch"),
        items: [word("atHome"), word("park"), word("restaurant")].map((text, i) => ({ id: `${i}`, text })),
      },
      marks: [
        { item: "1" },
        { item: "1", by: "Ana" },
        { item: "1", by: "Louis" },
        { item: "0", by: "Mei" },
        { item: "2", by: "Sam" },
      ],
    },
    habits: {
      config: {
        items: [
          { id: "reading", text: word("reading") },
          { id: "swimming", text: word("swimming"), times: 2 },
        ],
      },
    },
    turns: {
      config: {
        text: word("plants"),
        items: ["Ana", "Louis", "Mei"].map((text, i) => ({ id: `${i}`, text })),
        every: "week",
        each: 1,
        turn: { from: day(-3), first: "1" },
      },
    },
    buttons: {
      config: {
        buttons: [
          { name: word("oneMore"), act: "value", value: "guests", add: 1 },
          { name: word("fewer"), act: "value", value: "guests", add: -1 },
          { name: word("planDay"), act: "ask", text: word("planDay") },
        ],
      },
    },
    memories: { config: {} },
    album: { title: word("travel"), config: { folder_id: SAMPLE } },
    app: { config: { app: SAMPLE } },
    agenda: { config: {} },
    tasks: { config: {} },
    inbox: { config: {} },
    automations: { config: {} },
    brief: { config: {} },
    written: { config: { automation_id: SAMPLE } },
    space: { config: { space_id: SAMPLE } },
    clock: { config: { symbol: USUAL_SYMBOL } },
    ask: { config: {} },
    requests: { config: {} },
    files: { config: {} },
    folder: { config: {} },
    file: { config: { file_id: files[0]!.id } },
    mail: { config: {} },
    reminders: { config: {} },
    birthdays: { config: {} },
    goals: { config: {} },
    month: { config: {} },
    devices: { config: { connection_id: SAMPLE, devices: devices.map((d) => d.id) } },
    weather: { config: { place: "Porto", lat: 41.15, lon: -8.61 } },
    currencies: { config: { currency: "EUR", into: ["USD", "GBP", "JPY"], amount: 100 } },
    links: {
      config: {
        links: [
          { name: "Wikipedia", url: "https://www.wikipedia.org/" },
          { name: "OpenStreetMap", url: "https://www.openstreetmap.org/" },
          { name: "GitHub", url: "https://github.com/" },
          { name: "YouTube", url: "https://www.youtube.com/" },
        ],
      },
    },
    qr: {
      title: "OpenStreetMap",
      config: { text: "https://www.openstreetmap.org/" },
    },
    countdown: { title: word("trip"), config: { day: day(24), symbol: USUAL_SYMBOL } },
    timer: { config: { minutes: 25, symbol: USUAL_SYMBOL } },
    image: { config: { file_id: SAMPLE } },
    media: { config: { file_id: files[2]!.id } },
    scene: { config: { file_id: SAMPLE } },
    news: { config: { feeds: ["https://paper.example/"], outside: true } },
    site: { title: word("siteTitle"), config: { url: "https://bakery.example/", outside: true } },
    html: { config: { html: `<p>${word("breathe")}</p>` } },
    spending: { config: {} },
    health: { config: {} },
    bank: { config: {} },
    server: { config: {} },
    terminal: { config: {} },
  };

  return {
    tiles,
    habits: {
      days: {
        reading: [1, 2, 3, 4, 5, 6, 7, 8].map((n) => day(-n)),
        swimming: [0, 3, 8, 11, 15, 18].map((n) => day(-n)),
      },
    },
    values: [
      value("guests", "number", word("guests"), 6, { min: 0, max: 20, step: 1 }),
      value("budget", "number", word("budget"), 120, { min: 0, max: 300, step: 10, unit: "EUR" }),
      value("outside", "switch", word("outside"), true),
    ],
    table: {
      id: SAMPLE,
      name: word("expenses"),
      color: "blue",
      can_edit: true,
      created_by_agent: false,
      position: 0,
      rows: spent.length,
      updated_at: made,
      workspace_id: SAMPLE,
      views: [],
      fields: [
        field("what", word("what"), "text", 0),
        field("kind", word("kind"), "choice", 1, { choices: KINDS }),
        field("amount", word("amount"), "money", 2, { currency: "EUR" }),
        field("day", word("day"), "date", 3),
      ],
    },
    rows: {
      labels: {},
      total: spent.length,
      rows: spent.map(([what, kind, amount, from], i) => ({
        id: id(`row-${i}`),
        // The document of the API says that a row holds any object, which its types cannot.
        cells: { what, kind, amount, day: day(from) } as unknown as Record<string, never>,
        position: i,
        created_at: made,
        updated_at: made,
        created_by_agent: false,
      })),
    },
    summary: {
      labels: {},
      groups: KINDS.map((k) => ({
        value: k.id,
        count: spent.filter(([, kind]) => kind === k.id).length,
        measures: [sum(k.id)],
      })),
      total: { count: spent.length, measures: [sum()] },
    },
    calendars: {
      accounts: [
        {
          id: SAMPLE,
          kind: "caldav",
          label: SAMPLE,
          status: "active",
          failures: 0,
          created_at: made,
          next_sync_at: ago(-1),
        },
      ],
      calendars: [],
      providers: { google: false, microsoft: false },
    },
    events: {
      cut: false,
      occurrences: [
        event(word("market"), 0, null),
        event(word("coffee"), 1, 10),
        event(word("meeting"), 1, 14),
        event(word("dentist"), 3, 9),
        event(word("swimming"), 5, 18),
        event(word("trip"), 9, null, 3),
        event(word("cinema"), -4, 20),
        event(word("swimming"), -9, 18),
      ],
    },
    tasks: [
      task(word("call"), 0, 3),
      task(word("invoice"), 1, 2),
      task(word("trip"), 4, 0, 2, 5),
      task(word("plants"), 6),
    ],
    inbox: { pending_approvals: 1, pending_proposals: 0, unread: 4 },
    subjects: [subject(word("morning"), 1, 2), subject(word("trip"), 3, 7)],
    automations: [automation(word("morning"), 9), automation(word("plants"), 31)],
    kept: {
      text: {
        automation_id: SAMPLE,
        name: "",
        own: true,
        asks: "",
        time: "08:00",
        days: ["MO", "TU", "WE", "TH", "FR", "SA", "SU"],
        timezone: zone,
        monthly_budget_micros: 1_000_000,
        spent_micros: 140_000,
        state: "on",
        writing: false,
        next_at: at(1, 8),
        last: { run_id: SAMPLE, text: word("written"), at: ago(3) },
        pages: [],
      },
      currency: "EUR",
    },
    brief: { brief: null, last: { run_id: SAMPLE, text: word("brief"), at: at(0, 7, 30) } },
    home: { devices, commands: true },
    news: {
      name: word("newsSite"),
      items: [word("newsHall"), word("newsPaths"), word("newsSundays")].map((title, i) => ({
        title,
        url: `https://paper.example/${i}`,
        at: ago(2 + 7 * i),
      })),
    },
    threads: [
      thread(word("lunch"), ["Ana", "Louis"], 1, true),
      thread(word("planTrip"), ["Mei", "Ana"], 20),
      thread(word("weekend"), ["Louis"], 47),
    ],
    requests: [request(word("weekend"), 1), request(word("planTrip"), 5), request(word("sumUp"), 26)],
    mail: {
      accounts: 1,
      failed: [],
      messages: [
        { account_id: SAMPLE, uid: 1, from: "Ana", subject: word("sundayPhotos"), date: ago(1) },
        { account_id: SAMPLE, uid: 2, from: word("library"), subject: word("booksDue"), date: ago(6) },
        { account_id: SAMPLE, uid: 3, from: "Louis", subject: word("lunch"), date: ago(23) },
      ],
    },
    reminders: [
      reminder(word("call"), 1, 9, "never"),
      reminder(word("plants"), 2, 18, "weekly"),
      reminder(word("keys"), 9, 8, "never"),
    ],
    birthdays: [person("Ana", 3, 33), person("Louis", 12, 41), person("Mei", 27, 8)],
    goals: { on: true, goals: [goal(word("goal"), 4, "working"), goal(word("planTrip"), 2, "waiting")] },
    usage: now.getDate() > 1 ? [used(0, 12), used(-1, 408)] : [used(0, 12)],
    budgets: {
      currency: "EUR",
      budgets: [budget("day", 12, 50), budget("month", now.getDate() > 1 ? 420 : 12, 1000)],
    },
    health: {
      on: true,
      online_allowed: false,
      phones: [{ source: SAMPLE, days: 1, first_day: today, last_day: today, sent_at: made }],
    },
    healthDays: [{ day: today, steps: 7_240, sleep_minutes: 452, heart_resting: 61, weight: 68.4 }],
    bank: {
      on: true,
      accounts: [account(word("account"), "1284.50"), account(word("savings"), "6200.00")],
      enable_site: "",
      simplefin_site: "",
      redirect_url: "",
      sources: [],
    },
    server: {
      by_manager: false,
      processors: 8,
      cpu_percent: 18,
      memory_bytes: 5.2 * GIB,
      memory_total_bytes: 16 * GIB,
      disk_bytes: 92 * GIB,
      disk_total_bytes: 250 * GIB,
      gpus: [],
      parts: [],
    },
    checks: { checked_at: made, checks: [], instance: true, version: "" },
    rates: { day: today, per_euro: { EUR: 1, USD: 1.17, GBP: 0.87, JPY: 183.2 } },
    weather: {
      temperature: 19,
      feels_like: 18,
      code: 1,
      daylight: true,
      wind: 14,
      days: [
        [1, 21, 13, 0],
        [0, 23, 14, 0],
        [3, 20, 13, 20],
        [61, 17, 11, 80],
        [2, 19, 12, 10],
        [0, 22, 13, 0],
      ].map(([code, high, low, rain], i) => ({ day: day(i), code, high, low, rain })),
    },
    folders,
    files,
    listing: { workspace_id: SAMPLE, folders, files, path: [] },
    scene: SCENE,
  };
}

/** A ball that rolls around a small tower. */
const FRAMES = 60;
const SCENE: SceneView = {
  fps: 20,
  bodies: [
    { shape: "box", size: [4, 4, 0.2], at: [0, 0, -0.1], color: "#8fb7a5" },
    { shape: "cylinder", size: [0.7, 1.6], at: [0, 0, 0.8], color: "#d9a441" },
    { shape: "cone", size: [0.95, 0.9], at: [0, 0, 2.05], color: "#c05b4d" },
    {
      shape: "sphere",
      size: [0.3],
      color: "#4d79c0",
      path: Array.from({ length: FRAMES + 1 }, (_, i) => {
        const turn = (i / FRAMES) * 2 * Math.PI;
        return [1.45 * Math.cos(turn), 1.45 * Math.sin(turn), 0.3];
      }),
    },
  ],
};
