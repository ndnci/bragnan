/**
 * What a request looks like while the assistant works on it, built from the run's events (the same
 * events the web app follows): the streamed answer, the actions taken and the approvals asked.
 */
import { readCheck, type Check } from "./check";
import { type Shown, readService, type AskedService } from "./asked";
import { blockedOf, type Blocked } from "./blocks";
import { modelFailure, picturesUnseen, type ModelFailure, type PicturesUnseen } from "./modelTrouble";
import { readAsks, type ServerAsks } from "./question";
import type { PlanStep } from "./stages";
import { givesWay, handedBy, type GivesWay, type OtherRequest } from "./urgent";
import { NO_WORK, withAloud, withPhase, withStep, withThought, withYours, type Work } from "./work";

export type RunPhase =
  "queued" | "running" | "waiting_user" | "paused" | "succeeded" | "failed" | "cancelled";

/** How a text from outside was found to be a trap: words nobody sees, or orders that a model read in it. */
export type Trap = "hidden" | "orders";

export const trapOf = (value: unknown): Trap | null =>
  value === "hidden" || value === "orders" ? value : null;

export interface RunStep {
  id: string;
  /** `tool`, or what else it did, as asking a colleague. */
  kind: string;
  /** Its name in the program, as `web_search`, which the app says in the person's language;
   *  `title` is in English. */
  tool: string | null;
  title: string;
  status: string;
  summary: string | null;
  /** What it created or changed: `task`, `api`… with its id. */
  subject?: { kind: string; id: string } | null;
  /** What it waits for while it runs, or what was full when it failed (ADR-0142). */
  blocked?: Blocked | null;
  /** Since when it waits. */
  since?: string | null;
  /** What it brought back was made to steer Bragnan (ADR-0196). */
  trap?: Trap | null;
}

export interface Approval {
  id: string;
  tool: string | null;
  title: string;
  risk: "low" | "sensitive" | "critical";
  summary: string;
  /** What to show, one thing after the other; empty when `summary` says everything. */
  shown: Shown[];
  canRemember: boolean;
  /** The connected service it goes to: everything of it can be allowed for longer. */
  service: AskedService | null;
  /** The name of the automation that asks, and will again at each run (ADR-0268). */
  automation: string | null;
  /** What a connected service asks, instead of an approval (ADR-0164). */
  question: ServerAsks | null;
  /** Why it asks although it may be allowed for good: what the request read could be steering it
   *  (`outside_content`), or it is about an address nobody gave (`unknown_address`). */
  reason: string | null;
  /** What it would send, what does not fit, or what a check says (`secret`, `second_opinion`, `own_check`). */
  reasonDetail: string | null;
  /** Those asked at the same time share it: one answer settles them. */
  batchId: string;
  status: string;
}

/** Those asked at the same time together, in the order they were asked; what is answered stays apart. */
export function approvalBatches<A extends Pick<Approval, "id" | "batchId" | "status">>(
  approvals: readonly A[],
): [A, ...A[]][] {
  const batches = new Map<string, [A, ...A[]]>();
  for (const a of approvals) {
    const key = a.status === "pending" ? a.batchId : `answered-${a.id}`;
    const batch = batches.get(key);
    if (batch) batch.push(a);
    else batches.set(key, [a]);
  }
  return [...batches.values()];
}

/** A request that was filed by itself, or could be (ADR-0116). */
export interface Filed {
  title: string;
  /** What happened, or what is proposed. */
  what: "moved" | "openedNew" | "joined" | "exists" | "looksLike" | "looksNew";
  /** What undoes it, or accepts it: a topic there is, or a title for a new one. */
  action: {
    kind: "putBack" | "keepApart" | "moveThere" | "makeNew";
    to: string | { title: string };
    /** The topic it was in, for `putBack`. */
    title?: string;
  };
  /** A proposal can be refused: the topic it stays in then. */
  stay?: string;
  /** The person had filed a close request there by hand (ADR-0134). */
  learned?: boolean;
}

/** What `context.routed` says, when there is something to undo or to accept. */
function filed(p: Payload): Filed | null {
  const title = str(p.title);
  if (!title) return null;
  const from = (p.from ?? {}) as Payload;
  const proposed = (p.proposed ?? {}) as Payload;
  const [there, name] = [str(proposed.context_id), str(proposed.title)];
  if (name) {
    const stay = str(p.context_id) ?? undefined;
    return there
      ? { title: name, what: "looksLike", action: { kind: "moveThere", to: there }, stay }
      : { title: name, what: "looksNew", action: { kind: "makeNew", to: { title: name } }, stay };
  }
  const learned = p.learned === true ? { learned: true } : {};
  const before = str(from.id);
  if (before)
    return {
      title,
      what: p.created === true ? "openedNew" : "moved",
      action: { kind: "putBack", to: before, title: str(from.title) ?? "" },
      ...learned,
    };
  if (typeof p.apart === "string")
    return {
      title,
      what: p.asked_new === true ? "exists" : "joined",
      action: { kind: "keepApart", to: { title: p.apart || title } },
      ...learned,
    };
  return null;
}

export interface RunView {
  phase: RunPhase;
  text: string;
  steps: RunStep[];
  /** What it means to do, when it made a plan. */
  plan: PlanStep[];
  approvals: Approval[];
  /** What went wrong, in the words of the server or of the provider of the model. */
  error: string | null;
  /** What the model failed at, when it is why the request failed: said in a sentence of the app. */
  failure: ModelFailure | null;
  /** The pictures its model could not read (ADR-0145). */
  unseen: PicturesUnseen | null;
  /**
   * The limit it waits at with what it found, while paused there (ADR-0098): `request_budget`,
   * `cost_unknown` (a budget that cannot be followed) and `time_limit` may be the person's own, the
   * others are the instance's.
   */
  limit: string | null;
  /** Set when it stopped before its end: the answers it offers to go on, or none of its own. */
  choices: string[] | null;
  /** Asked to pause, which it does once its step ends. */
  pausing: boolean;
  /** The request it waits for (ADR-0172, ADR-0173): it goes on by itself after it. */
  givesWay: GivesWay | null;
  /** The request that handed it over. */
  handedBy: OtherRequest | null;
  /** Asked to stop, which it does in a moment. */
  stopping: boolean;
  /** Asked to answer with what it found. */
  concluding: boolean;
  /** What its stream said last of its conversation: everything is accepted there, or not any more (ADR-0283). */
  acceptAll: boolean | null;
  /** How many times what it works with was changed since: its deep research, its fast mode, its limits. */
  changes: number;
  filed: Filed | null;
  /** What it thought, said and did on the way, and how long it worked. */
  work: Work;
  /** The check of its answer before it is given (ADR-0237). */
  check: Check | null;
}

export const emptyRun: RunView = {
  phase: "queued",
  text: "",
  steps: [],
  plan: [],
  approvals: [],
  error: null,
  failure: null,
  unseen: null,
  limit: null,
  choices: null,
  pausing: false,
  givesWay: null,
  handedBy: null,
  stopping: false,
  concluding: false,
  acceptAll: null,
  changes: 0,
  filed: null,
  work: NO_WORK,
  check: null,
};

const terminal = new Set<RunPhase>(["succeeded", "failed", "cancelled"]);

/** What a request looks like from outside, in the states of the sphere (@bragnan/presence/states). */
export function presenceOf(
  v: RunView,
): "idle" | "thinking" | "working" | "speaking" | "waitingConfirmation" | "success" | "error" {
  if (v.phase === "succeeded") return "success";
  if (v.phase === "failed") return "error";
  if (v.phase === "cancelled") return "idle";
  // At a limit it waits for the person; paused by them, or for another request, it does not.
  if (v.phase === "paused") return v.limit ? "waitingConfirmation" : "idle";
  if (v.phase === "waiting_user" || v.approvals.some((a) => a.status === "pending"))
    return "waitingConfirmation";
  if (v.steps.some((s) => s.status === "running")) return "working";
  return v.text ? "speaking" : "thinking";
}

/**
 * The answer of a request that asks how to go on ends with the numbered list of its choices
 * (other screens have no buttons): without it, where the choices are buttons.
 */
export function withoutChoices(text: string, choices: readonly string[]): string {
  if (choices.length === 0) return text;
  const list = choices.map((c, i) => `${i + 1}. ${c}`).join("\n");
  return text.endsWith(list) ? text.slice(0, -list.length).trimEnd() : text;
}

export function isTerminal(phase: RunPhase): boolean {
  return terminal.has(phase);
}

type Payload = Record<string, unknown>;

function str(v: unknown): string | undefined {
  return typeof v === "string" ? v : undefined;
}

/** Applies one event (`event` name, `data` as sent by the server) to the view. */
export function applyEvent(v: RunView, event: string, data: string): RunView {
  let parsed: Payload;
  try {
    parsed = JSON.parse(data) as Payload;
  } catch {
    return v;
  }
  if (event === "message.delta") {
    const text = str(parsed.text) ?? "";
    // A line break before the first word is no answer yet.
    if (!text || (!v.text && !text.trim())) return v;
    // A piece to add, or all of it so far for somebody who comes in the middle of it.
    return {
      ...v,
      phase: v.phase === "queued" ? "running" : v.phase,
      text: parsed.whole === true ? text : v.text + text,
    };
  }
  if (event === "thought.delta") return { ...v, work: withThought(v.work, str(parsed.text) ?? "") };
  const p = (parsed.payload ?? {}) as Payload;
  switch (event) {
    // What was said before some actions is no part of the answer.
    case "run.aloud":
      return { ...v, text: p.kind === "said" ? "" : v.text, work: withAloud(v.work, p) };
    case "message.created": {
      // Instructions the person added while it worked do not replace the answer.
      const content = str(p.content);
      if (p.role === "user") return { ...v, work: withYours(v.work, content ?? "") };
      return content?.trim() ? { ...v, text: content } : v;
    }
    case "run.check":
      return { ...v, check: readCheck(p) ?? v.check };
    case "context.routed":
      return { ...v, filed: filed(p) };
    case "step.created": {
      const id = str(p.step_id);
      if (!id || p.kind === "model" || v.steps.some((s) => s.id === id)) return v;
      const title = str(p.title) ?? str(p.tool) ?? "";
      return {
        ...v,
        work: withStep(v.work, id),
        steps: [
          ...v.steps,
          {
            id,
            kind: str(p.kind) ?? "tool",
            tool: str(p.tool) ?? null,
            title,
            status: str(p.status) ?? "running",
            summary: null,
          },
        ],
      };
    }
    case "plan.updated":
      return Array.isArray(p.steps) ? { ...v, plan: p.steps as PlanStep[] } : v;
    case "step.updated": {
      const id = str(p.step_id);
      if (!id) return v;
      const about = (p.subject ?? {}) as { kind?: unknown; id?: unknown };
      const [kind, of] = [str(about.kind), str(about.id)];
      return {
        ...v,
        steps: v.steps.map((s) =>
          s.id === id
            ? {
                ...s,
                status: str(p.status) ?? s.status,
                summary: str(p.summary) ?? s.summary,
                ...(kind && of ? { subject: { kind, id: of } } : {}),
                blocked: blockedOf(p.blocked),
                since: str(p.since) ?? null,
                trap: trapOf(p.trap),
              }
            : s,
        ),
      };
    }
    case "approval.requested": {
      const id = str(p.approval_id);
      if (!id || v.approvals.some((a) => a.id === id)) return v;
      const risk = p.risk === "low" || p.risk === "critical" ? p.risk : "sensitive";
      return {
        ...v,
        approvals: [
          ...v.approvals,
          {
            id,
            tool: str(p.tool) ?? null,
            title: str(p.title) ?? str(p.tool) ?? "",
            risk,
            summary: str(p.summary) ?? "",
            shown: Array.isArray(p.shown) ? (p.shown as Shown[]) : [],
            canRemember: p.can_remember === true,
            service: readService(p.service),
            automation: str(p.automation) ?? null,
            question: readAsks(p.question),
            reason: str(p.reason) ?? null,
            reasonDetail: str(p.reason_detail) ?? null,
            batchId: str(p.batch_id) ?? id,
            status: "pending",
          },
        ],
      };
    }
    case "approval.resolved": {
      const id = str(p.approval_id);
      return {
        ...v,
        approvals: v.approvals.map((a) => (a.id === id ? { ...a, status: str(p.status) ?? a.status } : a)),
      };
    }
    case "pictures.unseen":
      return { ...v, unseen: picturesUnseen(p) };
    case "run.choices":
      return {
        ...v,
        limit: p.limit === true ? (str(p.reason) ?? null) : v.limit,
        choices: Array.isArray(p.choices) ? p.choices.filter((c) => typeof c === "string") : [],
      };
    case "run.status": {
      const phase = str(p.status) as RunPhase | undefined;
      if (!phase) return v;
      const error = (p.error ?? null) as { code?: string; message?: string } | null;
      // Going on again, or over: it no longer waits at a limit.
      const works = phase === "queued" || phase === "running";
      const told = (asked: unknown, before: boolean) => (typeof asked === "boolean" ? asked : before);
      return {
        ...v,
        phase,
        work: withPhase(v.work, phase, parsed.created_at, p.stopped_at),
        // Taken up again: why it had failed is over too.
        error: error?.message ?? (works ? null : v.error),
        failure: error ? modelFailure(error.code) : works ? null : v.failure,
        limit: phase === "paused" ? v.limit : null,
        // Going on again: what stopped it is over.
        choices: works ? null : v.choices,
        pausing: phase === "running" && told(p.pause_requested, v.pausing),
        givesWay: givesWay(p),
        handedBy: handedBy(p) ?? v.handedBy,
        stopping: !isTerminal(phase) && told(p.cancel_requested, v.stopping),
        concluding: told(p.conclude, works && v.concluding),
        acceptAll: typeof p.accept_all === "boolean" ? p.accept_all : v.acceptAll,
      };
    }
    case "run.limits":
      return { ...v, changes: v.changes + 1 };
    default:
      return v;
  }
}
