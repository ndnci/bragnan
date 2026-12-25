// The cards of the requests (ADR-0094) in the demo. The recording holds runs, not a board that
// moves: the cards are worked out here from what each run did and when it started, so that a
// visitor sees several requests go on at once, as on a real instance.

import { blocks } from "./play";
import type { Item } from "./contract";

interface Request {
  run: Item;
  question: string;
  /** The topic its message went on with, or its own. */
  card: string;
  title: string;
  events: { type: string; payload: Item }[];
  /** When it was sent: the order of the cards. */
  askedAt: number;
  /** When its first event happens, `pace` after. */
  startedAt: number;
  /** Just sent here, and not opened yet: it plays from its start, however long the page took. */
  unopened: boolean;
  /** Milliseconds between two of its events. */
  pace: number;
  seen: boolean;
}

const item = (v: unknown): Item => (typeof v === "object" && v !== null ? (v as Item) : {});

/** A title from the first words, as the server makes one (crates/memory/src/contexts.rs). */
function titleFrom(text: string): string {
  const words = text
    .split(/\s+/)
    .map((w) => w.replace(/^[^\p{L}\p{N}'-]+|[^\p{L}\p{N}'-]+$/gu, ""))
    .filter(Boolean)
    .slice(0, 7)
    .join(" ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

const wordsOf = (q: string | null) => (q ?? "").toLowerCase().split(/\s+/).filter(Boolean);
const holds = (text: string, words: readonly string[]) => words.every((w) => text.includes(w));

export class DemoBoard {
  private requests: Request[] = [];
  /** The requests of cards put away: over, all of them. */
  private gone = new Set<string>();

  constructor(
    private readonly now: () => number,
    private readonly iso: (at: number) => string,
  ) {}

  /** A request sent here, or one of the recording: over long ago, or just started (`pace`). */
  add(
    run: Item,
    question: string,
    stream: string,
    how: { startedAt: number; pace: number; seen?: boolean; topic?: string; sent?: boolean },
  ) {
    const events = blocks(stream).flatMap((b) => {
      if (b.type === "message.delta") return [];
      try {
        return [{ type: b.type, payload: item(item(JSON.parse(b.data)).payload) }];
      } catch {
        return [];
      }
    });
    const filed = item(events.find((e) => e.type === "context.routed")?.payload);
    const topic = how.topic ?? (typeof filed.context_id === "string" ? filed.context_id : String(run.id));
    const known = this.requests.find((r) => r.card === topic);
    this.requests = this.requests.filter((r) => r.run.id !== run.id);
    this.requests.push({
      run,
      question,
      events,
      card: topic,
      title: known?.title ?? (typeof filed.title === "string" ? filed.title : titleFrom(question)),
      askedAt: how.startedAt,
      startedAt: how.startedAt,
      unopened: how.sent ?? false,
      pace: how.pace,
      seen: how.seen ?? false,
    });
  }

  /** How many events of a request already happened: opening it again does not play them again. */
  happened(run: string): number {
    if (this.gone.has(run)) return Infinity;
    const r = this.requests.find((x) => x.run.id === run);
    if (r?.unopened) {
      r.unopened = false;
      r.startedAt = this.now();
      return 0;
    }
    return r ? Math.max(0, Math.floor((this.now() - r.startedAt) / r.pace)) : 0;
  }

  /** Where a request is at: what its events said up to now. */
  private told(r: Request) {
    const at = this.now();
    const shown = r.events.slice(0, Math.max(0, Math.floor((at - r.startedAt) / r.pace)));
    let status = "queued";
    let plan: unknown = null;
    const steps: Item[] = [];
    for (const { type, payload } of shown) {
      if (type === "run.status" && typeof payload.status === "string") status = payload.status;
      else if (type === "plan.updated") plan = payload.steps ?? null;
      else if (type === "step.created" && payload.kind !== "model")
        steps.push({
          id: payload.step_id,
          kind: payload.kind ?? "tool",
          title: payload.title ?? "",
          tool: payload.tool ?? null,
          status: payload.status ?? "running",
        });
      else if (type === "step.updated") {
        const step = steps.find((s) => s.id === payload.step_id);
        if (step && payload.status) step.status = payload.status;
      }
    }
    const over = ["succeeded", "failed", "cancelled"].includes(status);
    const state = !over ? status : status === "cancelled" ? "stopped" : r.seen ? "done" : "unread";
    return { status, state, plan, steps, over, endedAt: r.startedAt + r.events.length * r.pace };
  }

  cards(): Item[] {
    const topics = new Map<string, Request[]>();
    for (const r of this.requests) topics.set(r.card, [...(topics.get(r.card) ?? []), r]);
    return [...topics.values()]
      .map((all) => all.sort((a, b) => b.askedAt - a.askedAt))
      .sort((a, b) => b[0]!.askedAt - a[0]!.askedAt)
      .map((all) => {
        const r = all.find((x) => !this.told(x).over) ?? all[0]!;
        const { status, state, plan, steps, over, endedAt } = this.told(r);
        return {
          id: r.card,
          context_id: r.card,
          title: r.title,
          run_id: r.run.id,
          conversation_id: r.run.conversation_id,
          question: r.question,
          state,
          status,
          plan,
          steps,
          requests: all.length,
          created_at: this.iso(r.askedAt),
          finished_at: over ? this.iso(endedAt) : null,
          asked_at: this.iso(all[0]!.askedAt),
        };
      });
  }

  /** Every topic, as the server lists them: filtered, sorted, one page of them. */
  topics(
    asked: URLSearchParams,
    shown: (text: string) => string,
    /** What a request used, as Activity recorded it. */
    used: (run: string) => { tokens: number; cost_micros: number } = () => ({ tokens: 0, cost_micros: 0 }),
  ): Item {
    const words = wordsOf(asked.get("q"));
    const states = (asked.get("states") ?? "").split(",").filter(Boolean);
    const all = this.cards()
      .map((card) => {
        const own = this.requests.filter((r) => r.card === card.id);
        const { id, context_id, title, run_id, conversation_id, question, state, requests, asked_at } = card;
        const first_at = this.iso(Math.min(...own.map((r) => r.askedAt)));
        const spent = own.map((r) => used(String(r.run.id)));
        const said = [String(title), ...own.map((r) => r.question)].map(shown).join(" ");
        const topic = {
          id,
          context_id,
          title,
          run_id,
          conversation_id,
          question,
          state,
          requests,
          tokens: spent.reduce((n, u) => n + u.tokens, 0),
          cost_micros: spent.reduce((n, u) => n + u.cost_micros, 0),
          first_at,
          asked_at,
        };
        return { topic, said: said.toLowerCase() };
      })
      .filter(
        ({ topic, said }) =>
          holds(said, words) && (states.length === 0 || states.includes(String(topic.state))),
      )
      .map(({ topic }) => topic as Item);
    const by =
      {
        first_asked: "first_at",
        title: "title",
        requests: "requests",
        tokens: "tokens",
        cost: "cost_micros",
      }[asked.get("sort") ?? ""] ?? "asked_at";
    const value = (t: Item) => (by === "title" ? shown(String(t.title)) : t[by]);
    const way = asked.get("ascending") === "true" ? 1 : -1;
    all.sort((a, b) => {
      const [x, y] = [value(a), value(b)];
      return (
        way * (typeof x === "number" && typeof y === "number" ? x - y : String(x).localeCompare(String(y)))
      );
    });
    const from = Number(asked.get("offset") ?? 0);
    return { total: all.length, topics: all.slice(from, from + Number(asked.get("limit") ?? 50)) };
  }

  /** The last requests, those that hold these words when there are some. */
  recent(q: string | null, limit: number, shown: (text: string) => string): Item[] {
    const words = wordsOf(q);
    return [...this.requests]
      .sort((a, b) => b.askedAt - a.askedAt)
      .filter((r) => holds(`${shown(r.question)} ${shown(r.title)}`.toLowerCase(), words))
      .slice(0, limit)
      .map((r) => ({
        run_id: r.run.id,
        conversation_id: r.run.conversation_id,
        question: r.question,
        status: this.told(r).status,
        context_id: r.card,
        context_title: r.title,
        created_at: this.iso(r.askedAt),
      }));
  }

  /** The requests that hold every word, or one of them (`any`), the last asked first. */
  search(q: string | null, shown: (text: string) => string, any = false): Item[] {
    const words = wordsOf(q).filter((w) => !any || w.length > 3);
    if (words.length === 0) return [];
    return [...this.requests]
      .sort((a, b) => b.askedAt - a.askedAt)
      .flatMap((r) => {
        const answer = r.events.findLast((e) => e.type === "message.created")?.payload.content;
        const [question, title, said] = [r.question, r.title, typeof answer === "string" ? answer : ""].map(
          shown,
        );
        const text = `${question} ${title} ${said}`.toLowerCase();
        if (!(any ? words.some((w) => text.includes(w)) : holds(text, words))) return [];
        const at = said!.toLowerCase().indexOf(words[0]!);
        const excerpt = at < 0 ? question! : said!.slice(Math.max(0, at - 80), at + 160).trim();
        return [
          {
            run_id: r.run.id,
            conversation_id: r.run.conversation_id,
            context_id: r.card,
            title: r.title,
            question: r.question,
            state: this.told(r).state,
            excerpt,
            created_at: this.iso(r.askedAt),
          },
        ];
      });
  }

  topic(run: string): Item | null {
    const card = this.requests.find((r) => r.run.id === run)?.card;
    if (card === undefined) return null;
    const all = this.requests.filter((r) => r.card === card).sort((a, b) => a.askedAt - b.askedAt);
    return {
      context_id: card,
      title: all[0]!.title,
      requests: all.map((r) => ({
        run_id: r.run.id,
        conversation_id: r.run.conversation_id,
        question: r.question,
        status: this.told(r).status,
        created_at: this.iso(r.askedAt),
      })),
    };
  }

  /** Its answer was read on screen, where it plays at its own pace: it is over here too. */
  seen(run: string) {
    const r = this.requests.find((x) => x.run.id === run);
    if (!r) return;
    if (!this.told(r).over) r.startedAt = this.now() - (r.events.length + 1) * r.pace;
    r.seen = true;
  }

  stop(run: string) {
    const r = this.requests.find((x) => x.run.id === run);
    if (!r || this.told(r).over) return;
    const done = Math.floor((this.now() - r.startedAt) / r.pace);
    r.events = [...r.events.slice(0, done), { type: "run.status", payload: { status: "cancelled" } }];
    r.startedAt = this.now() - r.events.length * r.pace;
  }

  has(run: string): boolean {
    return this.requests.some((r) => r.run.id === run);
  }

  /** Deletes a request, the others of its topic stay. False while it is at work. */
  erase(run: string): boolean {
    const r = this.requests.find((x) => x.run.id === run);
    if (r && !this.told(r).over) return false;
    this.gone.add(run);
    this.requests = this.requests.filter((x) => x !== r);
    return true;
  }

  putAway(card: string) {
    for (const r of this.requests) if (r.card === card) this.gone.add(String(r.run.id));
    this.requests = this.requests.filter((r) => r.card !== card);
  }
}
