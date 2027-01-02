// The texts that are kept up to date on the pages of the demo (ADR-0307). No model works here: the one that is there is written
// again as it was, and a new one says what it would hold.

import type { Item } from "./contract";

const PATH = /^\/api\/v1\/(?:kept-texts(?:\/([^/]+))?|automations\/([^/]+)\/(run|paused))$/;
/** What a text takes to be written. */
const WRITES_MS = 2_500;
const HOUR_MS = 3_600_000;

const ASKS = "What is on in town this week, in five lines at most";
const TOWN =
  "**This week in town**\n\n- Saturday: the plant market, by the river, from 9\n- Sunday: the museum is free all day\n- Until Friday: the lights of the old bridge\n- Tuesday: the library reads for children at 11";
const NEW =
  "This is the demo: no model works here. On your own Bragnan, what you asked would be written here, and written again as often as you say.";

type Said = { run_id: string; text: string; at: string };
type Kept = Item & {
  automation_id: string;
  asks: string;
  hours: number | null;
  state: string;
  spent_micros: number;
  last: Said | null;
};

export class DemoKept {
  private readonly texts = new Map<string, Kept>();
  /** Until when one is being written, and what it will say. */
  private readonly writing = new Map<string, { until: number; text: string }>();

  constructor(
    private readonly now: () => number,
    private readonly uuid: () => string,
    /** That of the limits of the fictional account. */
    private readonly currency: () => string = () => "EUR",
  ) {}

  /** The one of the first page: written this morning. */
  first(): string {
    const id = this.put({ asks: ASKS, hours: 6, monthly_budget_micros: 1_000_000 });
    this.writing.delete(id);
    const kept = this.texts.get(id)!;
    kept.spent_micros = 120_000;
    kept.last = this.said(TOWN, this.now() - 2 * HOUR_MS);
    return id;
  }

  has(method: string, path: string): boolean {
    const [there, , automation] = PATH.exec(path) ?? [];
    return !!there && (!automation || (method !== "GET" && this.texts.has(automation)));
  }

  /** Something that changes when one of them has been written. */
  signature(): string {
    this.settle();
    return [...this.texts.values()].map((k) => k.last?.run_id ?? "").join();
  }

  /** Answers a request about them; `undefined` when there is no such text. */
  answer(method: string, path: string, input: Item): unknown {
    this.settle();
    const [there, text, automation, act] = PATH.exec(path) ?? [];
    if (!there) return undefined;
    if (!text && !automation) return this.told(this.put(input));
    const kept = this.texts.get(text ?? automation!);
    if (!kept) return undefined;
    if (act === "run") {
      this.write(kept);
      return {
        id: this.uuid(),
        automation_id: kept.automation_id,
        trigger: "manual",
        status: "queued",
        scheduled_for: new Date(this.now()).toISOString(),
        cost_micros: 0,
      };
    }
    if (act === "paused") {
      kept.state = input.paused === true ? "paused" : "on";
      return { id: kept.automation_id, status: input.paused === true ? "paused" : "active" };
    }
    if (method === "PUT") this.put(input, kept.automation_id);
    return this.told(kept.automation_id);
  }

  private put(input: Item, id = this.uuid()): string {
    const was = this.texts.get(id);
    const hours = typeof input.hours === "number" ? input.hours : null;
    const asks = String(input.asks ?? "").trim();
    const kept: Kept = {
      spent_micros: was?.spent_micros ?? 0,
      last: was?.last ?? null,
      state: was?.state ?? "on",
      automation_id: id,
      name: typeof input.name === "string" ? input.name : asks.slice(0, 60),
      own: true,
      asks,
      hours,
      time: hours ? null : input.time,
      days: hours ? [] : input.days,
      timezone: "UTC",
      monthly_budget_micros: input.monthly_budget_micros,
      failed: null,
      pages: [],
    };
    this.texts.set(id, kept);
    if (was?.asks !== asks) this.write(kept);
    return id;
  }

  private write(kept: Kept) {
    const text = kept.asks === ASKS ? TOWN : NEW;
    this.writing.set(kept.automation_id, { until: this.now() + WRITES_MS, text });
  }

  private settle() {
    for (const [id, { until, text }] of this.writing) {
      if (until > this.now()) continue;
      this.writing.delete(id);
      const kept = this.texts.get(id)!;
      kept.last = this.said(text, until);
      kept.spent_micros += 4_000;
    }
  }

  private said(text: string, at: number): Said {
    return { run_id: this.uuid(), text, at: new Date(at).toISOString() };
  }

  private told(id: string): Item {
    const kept = this.texts.get(id)!;
    const then = new Date(this.now() + (kept.hours ?? 24) * HOUR_MS).toISOString();
    const text = { ...kept, writing: this.writing.has(id), next_at: kept.state === "on" ? then : null };
    return { text, currency: this.currency() };
  }
}
