// What the account that has a past lives with, and that no recording holds: appointments, reminders, automations, goals,
// birthdays, emails, health and bank accounts. The screens and the widgets of a page (ADR-0260) show the same ones. All of it is
// fiction, written here in English and shown in the language of the page (packages/i18n/messages/demo, `life`).

import { isItem, type Item } from "./contract";
import type { State } from "./state";

const V1 = "/api/v1";
const DAY_MS = 86_400_000;
/** Days until the trip, for its page as for its calendar. */
export const LEAVES_IN = 12;
/** Micros a day of requests cost, the most recent day first; it starts again after the last. */
const COSTS = [210_000, 340_000, 120_000, 460_000, 280_000, 90_000, 150_000, 390_000, 310_000];
const LIMIT = 15_000_000;
/** Steps, minutes of sleep, resting heart rate and weight, from today back. */
const HEALTH = [
  [6240, 441, 58, 71.8],
  [9120, 415, 59, null],
  [7435, 462, 57, 72.0],
  [11280, 398, 60, null],
  [5210, 476, 58, 72.1],
  [8690, 430, 59, null],
  [10340, 452, 58, 72.3],
] as const;

const items = (v: unknown): Item[] => (Array.isArray(v) ? (v as unknown[]).filter(isItem) : []);
const plain = (text: string) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

export class DemoLife {
  private lines: Item[] = [];
  private filled = false;

  constructor(private readonly state: State) {}

  private get now(): number {
    return Date.parse(this.state.now());
  }

  private day(from: number): string {
    return new Date(this.now + from * DAY_MS).toISOString().slice(0, 10);
  }

  private at(from: number, time: string): string {
    return `${this.day(from)}T${time}:00Z`;
  }

  /** Days until the next one of a day of the week, today excepted (0 is Sunday). */
  private until(weekday: number): number {
    return (weekday - new Date(this.now).getUTCDay() + 7) % 7 || 7;
  }

  /** What the demo has data for is on, in the menus and in the lists of features. */
  private turnOn(...ids: string[]) {
    const features = this.state.object(`${V1}/me`)?.features;
    if (Array.isArray(features)) for (const id of ids) if (!features.includes(id)) features.push(id);
    for (const list of ["features", "admin/features"])
      for (const one of items(this.state.entries.get(`GET ${V1}/${list}`)?.body))
        if (ids.includes(String(one.id))) one.on = true;
  }

  fill() {
    this.filled = true;
    this.turnOn("health_data", "bank_accounts");
    this.calendar();
    this.birthdays();
    this.reminders();
    this.automations();
    this.goals();
    this.budget();
    this.bank();
    this.state.put(`${V1}/health-data`, {
      ...this.state.make("HealthDataOverview", { on: true, online_allowed: false }),
      phones: [
        {
          source: "android",
          days: HEALTH.length,
          first_day: this.day(1 - HEALTH.length),
          last_day: this.day(0),
          sent_at: this.at(0, "06:40"),
        },
      ],
    });
  }

  /** Every appointment in one long list: a week or a month reads its own part of it (`answer`). */
  private calendar() {
    const { calendars } = this.state.object(`${V1}/calendar/accounts`) ?? {};
    const calendar_id = items(calendars).find((c) => c.is_primary === true)?.id;
    if (!calendar_id) return;
    const occurrences: Item[] = [];
    const add = (title: string, days: number[], from: string, to: string, more: Item = {}) => {
      const event = this.state.make("CalendarEvent", {
        calendar_id,
        title,
        all_day: false,
        start: this.at(days[0]!, from),
        end: this.at(days[0]!, to),
        rrule: days.length > 1 ? "FREQ=WEEKLY" : null,
        ...more,
      });
      this.state.put(`${V1}/calendar/events/${String(event.id)}`, event);
      for (const day of days)
        occurrences.push({
          ...this.state.make("CalendarOccurrence", {
            ...event,
            start: this.at(day, from),
            end: this.at(day, to),
          }),
          event_id: event.id,
          recurring: days.length > 1,
          status: "confirmed",
          writable: true,
        });
    };
    add("Garden plan with Leo", [0], "09:30", "10:15", { location: "At home" });
    add("Lunch with Sam", [0], "12:30", "13:30", { location: "Riverside Café" });
    add("Order the seeds", [0], "17:00", "17:15");
    add("The plumber, for the kitchen tap", [1], "08:30", "09:30", { location: "At home" });
    add("Visit for the roof", [3], "14:00", "15:00", { location: "At home" });
    const lesson = this.until(3);
    add(
      "Portuguese with Grace",
      [-14, -7, 0, 7, 14, 21, 28].map((n) => n + lesson),
      "18:30",
      "19:30",
    );
    add("Reading club", [this.until(4)], "19:00", "21:00", { location: "Old Town Library" });
    add("Train to Lisbon", [LEAVES_IN], "08:10", "17:40", { location: "Platform 4" });
    add("Tile museum", [LEAVES_IN + 1], "14:00", "16:00", { location: "Lisbon" });
    const range = new URLSearchParams({ from: this.at(-60, "00:00"), to: this.at(120, "00:00") });
    this.state.put(`${V1}/calendar/events?${range.toString()}`, { occurrences, cut: false });
  }

  /** Two of the people it knows have a birthday soon. */
  private birthdays() {
    const known = items(this.state.entries.get(`GET ${V1}/people`)?.body);
    const soon: Item[] = [];
    for (const [name, days, turns] of [
      ["Nora Blake", 6, 38],
      ["Sam Rivera", 41, 35],
    ] as const) {
      const person = known.find((p) => p.name === name);
      if (!person) continue;
      const next = this.day(days);
      const [year, month, day] = next.split("-").map(Number) as [number, number, number];
      const born = { birth_day: day, birth_month: month, birth_year: year - turns };
      this.state.change(
        String(person.entity_id),
        { ...born, next_birthday: next, age: turns - 1 },
        "entity_id",
      );
      soon.push({ ...person, ...born, next_birthday: next, age: turns - 1 });
    }
    if (soon.length > 0) this.state.put(`${V1}/people/birthdays`, soon);
    this.state.entries.delete(`GET ${V1}/people/birthdays?days=60`);
  }

  private reminders() {
    const make = (text: string, next_at: string, repeat = "never") =>
      this.state.make("PersonalReminder", { text, next_at, repeat, timezone: "UTC" });
    const list = [
      make("Water the lemon tree", this.at(1, "08:00"), "weekly"),
      make("Bring the letters to the reading club", this.at(this.until(4), "18:00")),
      make("Print the words for the trip", this.at(LEAVES_IN - 2, "18:00")),
    ];
    for (const key of [`${V1}/reminders`, ...this.state.keysOf(`${V1}/reminders`).map((k) => k.slice(4))])
      this.state.put(key, list);
  }

  private automations() {
    const make = (name: string, schedule: string, next: string, prompt: string, done: number) =>
      this.state.make("Automation", {
        name,
        trigger: "schedule",
        schedule,
        schedule_kind: "rrule",
        timezone: "UTC",
        starts_at: this.at(-20, "08:00"),
        next_run_at: next,
        last_run_at: this.at(-1, "08:00"),
        action: "agent_run",
        action_config: { prompt },
        concurrency: "skip",
        catch_up: "latest",
        max_attempts: 3,
        status: "active",
        purpose: "automation",
        counts: { done, stopped: 0, failed: 0 },
      });
    const weekly = this.until(1);
    this.state.put(`${V1}/automations`, [
      make(
        "The day, every morning",
        "FREQ=DAILY;BYHOUR=7;BYMINUTE=30",
        this.at(1, "07:30"),
        "Tell me my appointments, what is due and the weather, in five lines.",
        20,
      ),
      make(
        "What moved on the roof",
        "FREQ=WEEKLY;BYDAY=MO;BYHOUR=9;BYMINUTE=0",
        this.at(weekly, "09:00"),
        "Read the emails about the roof and say what changed in the quotes.",
        3,
      ),
      make(
        "Trains to Lisbon",
        "FREQ=DAILY;BYHOUR=18;BYMINUTE=0",
        this.at(1, "18:00"),
        "Look at the trains to Lisbon and tell me if a strike or a delay is announced.",
        6,
      ),
    ]);
  }

  private goals() {
    const make = (goal: string, done_when: string, state: string, turns: number, note: string) =>
      this.state.make("Goal", {
        goal,
        done_when,
        state,
        turns,
        max_turns: 8,
        note,
        done: Array.from({ length: turns }, (_, i) => ({ turn: i + 1, verdict: "go_on" })),
        created_at: this.at(-3, "10:00"),
      });
    this.state.put(`${V1}/goals`, {
      on: true,
      goals: [
        make(
          "Find three plants that need little water",
          "Three plants, where to buy them and what they cost",
          "waiting",
          3,
          "Two are found: lavender and rock rose.",
        ),
        make(
          "Learn two hundred words before the trip",
          "Two hundred words known without looking",
          "waiting",
          5,
          "One hundred and forty so far.",
        ),
      ],
    });
  }

  private cost(back: number): number {
    return COSTS[back % COSTS.length]!;
  }

  private budget() {
    const today = Number(this.day(0).slice(8));
    const month = Array.from({ length: today }, (_, i) => this.cost(i)).reduce((a, b) => a + b, 0);
    const budgets = this.state.object(`${V1}/budgets`);
    if (!budgets) return;
    budgets.budgets = [
      this.state.make("BudgetDto", {
        scope: "user",
        period: "month",
        limit_micros: LIMIT,
        spent_micros: month,
        alert_percent: 80,
        hard_stop: true,
        editable: true,
        applies_to_you: true,
        period_start: `${this.day(0).slice(0, 7)}-01T00:00:00Z`,
      }),
    ];
  }

  private bank() {
    const source = this.state.make("BankSource", {
      kind: "file",
      label: "Riverside Bank",
      bank: "Riverside Bank",
      status: "ok",
      synced_at: this.at(0, "06:00"),
      created_at: this.at(-40, "10:00"),
    });
    const account = (name: string, balance: string, ending: string, lines: number) =>
      this.state.make("BankAccount", {
        source_id: source.id,
        name,
        bank: "Riverside Bank",
        currency: "EUR",
        balance,
        balance_on: this.day(0),
        ending,
        lines,
        first_day: this.day(-12),
        last_day: this.day(-1),
      });
    const moves: [who: string, what: string, amount: string, back: number][] = [
      ["Riverside Café", "Card", "-14.60", 1],
      ["Old Town Market", "Card", "-38.25", 2],
      ["Riverside Nursery", "Seeds", "-27.90", 3],
      ["Electricity", "Direct debit", "-64.10", 4],
      ["Northwind Studio", "Salary", "2480.00", 6],
      ["Hotel in Alfama", "Deposit", "-180.00", 9],
      ["Old Town Library", "Yearly card", "-15.00", 12],
    ];
    const current = account("Current account", "2184.35", "4417", moves.length);
    const savings = account("Savings for the house", "8650.00", "9032", 0);
    this.lines = moves.map(([who, what, amount, back]) =>
      this.state.make("BankLine", {
        account_id: current.id,
        day: this.day(-back),
        who,
        what,
        amount,
        currency: "EUR",
        pending: false,
      }),
    );
    this.state.put(`${V1}/bank`, {
      ...this.state.make("BankOverview", { on: true }),
      sources: [source],
      accounts: [current, savings],
    });
  }

  /** What is asked for some days or some words, which no list written before can hold; `undefined` for the rest. */
  answer(url: URL): unknown {
    if (!this.filled) return undefined;
    const asked = url.searchParams;
    const text = (name: string) => asked.get(name) ?? "";
    switch (url.pathname) {
      case `${V1}/calendar/events`: {
        const [from, to] = [Date.parse(text("from")), Date.parse(text("to"))];
        const found = new Map<string, Item>();
        for (const k of this.state.keysOf(url.pathname)) {
          const body = this.state.entries.get(k)?.body;
          for (const o of isItem(body) ? items(body.occurrences) : [])
            if (Date.parse(String(o.start)) < to && Date.parse(String(o.end)) > from)
              found.set(`${String(o.event_id)} ${String(o.start)}`, o);
        }
        const occurrences = [...found.values()].sort((a, b) =>
          String(a.start).localeCompare(String(b.start)),
        );
        return { occurrences, cut: false };
      }
      case `${V1}/health-data/days`:
        // Its days were taken off: there is nothing left to show.
        if (items(this.state.object(`${V1}/health-data`)?.phones).length === 0) return [];
        return HEALTH.map(([steps, sleep_minutes, heart_resting, weight], i) => ({
          ...this.state.make("HealthDay", { steps, sleep_minutes, heart_resting, weight, workouts: [] }),
          day: this.day(-i),
        })).filter(
          (d) => (!asked.get("from") || d.day >= text("from")) && (!asked.get("to") || d.day <= text("to")),
        );
      case `${V1}/bank/lines`: {
        const words = plain(text("q")).split(/\s+/).filter(Boolean);
        const lines = this.lines.filter((l) => {
          const said = plain(`${this.state.shown(String(l.who))} ${this.state.shown(String(l.what))}`);
          const out = String(l.amount).startsWith("-");
          return (
            words.every((w) => said.includes(w)) &&
            (!asked.get("account") || l.account_id === asked.get("account")) &&
            (!asked.get("way") || (asked.get("way") === "out") === out) &&
            (!asked.get("from") || String(l.day) >= text("from")) &&
            (!asked.get("to") || String(l.day) <= text("to"))
          );
        });
        return { lines: lines.slice(Number(asked.get("skip") ?? 0)), more: false };
      }
      case `${V1}/mail/unread`: {
        const account_id = "0198c0de-0129-7000-8000-000000000900";
        const mail = (uid: number, from: string, subject: string, hours: number) => ({
          account_id,
          uid,
          from,
          subject,
          date: new Date(this.now - hours * 3_600_000).toISOString(),
        });
        return {
          accounts: 1,
          failed: [],
          messages: [
            mail(904, "Nora Blake", "The book for Thursday", 1),
            mail(903, "Hotel in Alfama", "Your room is ready from 14:00", 5),
            mail(902, "Tom Fisher", "Tomorrow at half past eight?", 20),
            mail(901, "Old Town Library", "Two books to bring back", 27),
          ],
        };
      }
      case `${V1}/usage`: {
        const recorded = items(this.state.entries.get(this.state.keysOf(url.pathname)[0] ?? "")?.body)[0];
        const days = Math.min(Number(asked.get("days") ?? 30), 90);
        return Array.from({ length: days }, (_, i) => {
          const cost_micros = this.cost(i);
          return {
            ...this.state.make("UsageDayDto", { model: String(recorded?.model ?? "offline") }),
            day: this.day(-i),
            calls: 6 + (i % 7),
            tokens_in: Math.round(cost_micros / 5),
            tokens_out: Math.round(cost_micros / 40),
            cost_micros,
          };
        }).reverse();
      }
      default:
        return undefined;
    }
  }
}
