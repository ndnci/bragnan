/**
 * The steps a request goes through, worked out from what the server says of it: the same on the web
 * and on the phone, above an answer and on the card of a request.
 */

import { isChecking, type Check } from "./check";

/** A step of the agent's plan (`update_plan`). */
export interface PlanStep {
  title: string;
  status: "pending" | "in_progress" | "done";
  /** What it is for, in a few words. */
  about?: string | null;
  /** One of `PLAN_ICONS`. */
  icon?: string | null;
}

/** An action, as far as telling the steps needs. */
export interface Action {
  id: string;
  kind: string;
  tool: string | null;
  status: string;
}

/** What a step of a plan is about, as the agent says it (`update_plan`, crates/agent). */
export const PLAN_ICONS = [
  "search",
  "read",
  "write",
  "think",
  "compare",
  "calculate",
  "calendar",
  "task",
  "mail",
  "message",
  "file",
  "web",
  "code",
  "person",
  "place",
  "money",
  "image",
  "data",
  "app",
  "check",
] as const;
export type PlanIcon = (typeof PLAN_ICONS)[number];

export type StageState =
  | "todo"
  | "now"
  /** It needs the person: an action to approve, the browser to take over. */
  | "waiting"
  | "paused"
  | "done"
  | "failed"
  | "stopped";

/** One of the steps a request goes through, as shown above its answer. */
export interface Stage<A extends Action = Action, G extends string = string> {
  /** Stays the same while the request goes on, so that what moves on screen is what changed. */
  id: string;
  state: StageState;
  /** Where its words and its icon come from. */
  from:
    | { kind: "understand" }
    /** It checks its answer before it gives it (ADR-0237). */
    | { kind: "check"; check: Check }
    | { kind: "answer" }
    | { kind: "plan"; title: string; about: string | null; icon: PlanIcon | null }
    /** Actions done one after the other on the same subject, without a plan. */
    | { kind: "actions"; group: G; steps: A[] };
}

/** What is known of a request. */
export interface Progress<A extends Action = Action> {
  /** The status of the run. */
  phase: string;
  steps: readonly A[];
  plan: readonly PlanStep[];
  approvals: readonly { status: string }[];
  /** The answer, as far as it is written. */
  text: string;
  /** The check of its answer, when it makes one. */
  check?: Check | null;
}

/** Keeping a plan and looking for tools are how it works, not something it does for the person. */
const INNER = new Set(["update_plan", "find_tools", "find_settings"]);
export const isInner = (s: Pick<Action, "tool">) => s.tool !== null && INNER.has(s.tool);
const RUNNING = (s: Action) => ["running", "pending", "waiting_user"].includes(s.status);

function known(icon: string | null | undefined): PlanIcon | null {
  return PLAN_ICONS.find((i) => i === icon) ?? null;
}

/** The actions, those that follow each other on one subject being one step. */
function grouped<A extends Action, G extends string>(
  steps: readonly A[],
  subject: (step: A) => G,
): Stage<A, G>[] {
  const stages: Stage<A, G>[] = [];
  for (const step of steps) {
    if (isInner(step)) continue;
    const group = subject(step);
    const last = stages.at(-1)?.from;
    if (last?.kind === "actions" && last.group === group) last.steps.push(step);
    else stages.push({ id: step.id, state: "done", from: { kind: "actions", group, steps: [step] } });
  }
  return stages;
}

function planned(plan: readonly PlanStep[]): Stage<never, never>[] {
  return plan.map((s, i) => ({
    id: `plan-${i}`,
    state: s.status === "done" ? "done" : "todo",
    from: { kind: "plan", title: s.title, about: s.about ?? null, icon: known(s.icon) },
  }));
}

/**
 * What a request goes through: understanding it, the steps of the agent's plan (its actions when
 * it made none), the check of its answer when it makes one, then the answer. Steps the agent adds or changes on the way are there at once.
 * Until the request ends, one step alone is neither done nor to do: the one it is at.
 */
export function stagesOf<A extends Action, G extends string>(
  view: Progress<A>,
  /** What an action is about: those that follow each other on one subject are one step. */
  subject: (step: A) => G,
): Stage<A, G>[] {
  const { phase, plan, steps, text, approvals } = view;
  const middle = plan.length > 0 ? planned(plan) : grouped(steps, subject);
  const check = view.check && view.check.state !== "unavailable" ? view.check : null;
  const all: Stage<A, G>[] = [
    { id: "understand", state: "done", from: { kind: "understand" } },
    ...middle,
    ...(check ? [{ id: "check", state: "todo" as const, from: { kind: "check" as const, check } }] : []),
    { id: "answer", state: "todo", from: { kind: "answer" } },
  ];
  const last = all.length - 1;
  /** Where it is once its work is done: at the check of a draft, else at its answer. */
  const end = isChecking(check) ? last - 1 : last;
  if (check?.state === "done") all[last - 1]!.state = "done";
  if (phase === "succeeded") {
    // A plan whose last steps were never ticked: the one it was at is done, the others were not.
    const at = plan.findIndex((s) => s.status === "in_progress");
    if (at >= 0) all[at + 1]!.state = "done";
    all[last]!.state = "done";
    return all;
  }

  const acting = steps.some((s) => RUNNING(s) && !isInner(s));
  let at: number;
  if (plan.length > 0) {
    const current = plan.findIndex((s) => s.status === "in_progress");
    const next = current >= 0 ? current : plan.findIndex((s) => s.status !== "done");
    at = next >= 0 ? next + 1 : end;
  } else if (acting) {
    at = middle.length;
  } else {
    at = text || middle.length > 0 || isChecking(check) ? end : 0;
  }
  const waits = phase === "waiting_user" || approvals.some((a) => a.status === "pending");
  all[at]!.state =
    phase === "failed"
      ? "failed"
      : phase === "cancelled"
        ? "stopped"
        : phase === "paused"
          ? "paused"
          : waits
            ? "waiting"
            : "now";
  return all;
}

/** The step to look at: the one it is doing, or where it ended. */
export function currentStage(stages: readonly Stage[]): number {
  const at = stages.findIndex((s) => s.state !== "done" && s.state !== "todo");
  return at >= 0 ? at : stages.findLastIndex((s) => s.state === "done");
}

/** What it is doing right now, for the sphere to say: the last action under way. */
export function doing<A extends Action>(steps: readonly A[]): A | null {
  return steps.findLast((s) => RUNNING(s) && !isInner(s)) ?? null;
}
