import type { PlanStep, RunStep, RunView } from "./runStream";
import { subjectOfTool, type ToolGroup } from "./tools";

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
export interface Stage {
  /** Stays the same while the request goes on, so that what moves on screen is what changed. */
  id: string;
  state: StageState;
  /** Where its words and its icon come from. */
  from:
    | { kind: "understand" }
    | { kind: "answer" }
    | { kind: "plan"; title: string; about: string | null; icon: PlanIcon | null }
    /** Actions done one after the other on the same subject, without a plan. */
    | { kind: "actions"; group: ToolGroup | "installed" | "helper"; steps: RunStep[] };
}

type View = Pick<RunView, "phase" | "steps" | "plan" | "approvals" | "text">;

/** Keeping a plan and looking for tools are how it works, not something it does for the person. */
const INNER = new Set(["update_plan", "find_tools", "find_settings"]);
const WAITING = (s: RunStep) => s.status === "waiting_user";
const RUNNING = (s: RunStep) => s.status === "running" || s.status === "pending" || WAITING(s);

function known(icon: string | null | undefined): PlanIcon | null {
  return PLAN_ICONS.find((i) => i === icon) ?? null;
}

/** The actions, those that follow each other on one subject being one step. */
function grouped(steps: readonly RunStep[]): Stage[] {
  const stages: Stage[] = [];
  for (const step of steps) {
    if (step.tool && INNER.has(step.tool)) continue;
    const group = step.kind === "tool" ? (subjectOfTool(step.tool) ?? "installed") : "helper";
    const last = stages.at(-1)?.from;
    if (last?.kind === "actions" && last.group === group) last.steps.push(step);
    else stages.push({ id: step.id, state: "done", from: { kind: "actions", group, steps: [step] } });
  }
  return stages;
}

function planned(plan: readonly PlanStep[]): Stage[] {
  return plan.map((s, i) => ({
    id: `plan-${i}`,
    state: s.status === "done" ? "done" : "todo",
    from: { kind: "plan", title: s.title, about: s.about ?? null, icon: known(s.icon) },
  }));
}

/**
 * What a request goes through: understanding it, the steps of the agent's plan (its actions when
 * it made none), then the answer. Steps the agent adds or changes on the way are there at once.
 * Until the request ends, one step alone is neither done nor to do: the one it is at.
 */
export function stagesOf(view: View): Stage[] {
  const { phase, plan, steps, text, approvals } = view;
  const middle = plan.length > 0 ? planned(plan) : grouped(steps);
  const all: Stage[] = [
    { id: "understand", state: "done", from: { kind: "understand" } },
    ...middle,
    { id: "answer", state: "todo", from: { kind: "answer" } },
  ];
  const last = all.length - 1;
  if (phase === "succeeded") {
    // A plan whose last steps were never ticked: the one it was at is done, the others were not.
    const at = plan.findIndex((s) => s.status === "in_progress");
    if (at >= 0) all[at + 1]!.state = "done";
    all[last]!.state = "done";
    return all;
  }

  const acting = steps.some((s) => RUNNING(s) && !(s.tool && INNER.has(s.tool)));
  let at: number;
  if (plan.length > 0) {
    const current = plan.findIndex((s) => s.status === "in_progress");
    const next = current >= 0 ? current : plan.findIndex((s) => s.status !== "done");
    at = next >= 0 ? next + 1 : last;
  } else if (acting) {
    at = last - 1;
  } else {
    at = text || middle.length > 0 ? last : 0;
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
export function doing(steps: readonly RunStep[]): RunStep | null {
  return steps.findLast((s) => RUNNING(s) && !(s.tool && INNER.has(s.tool))) ?? null;
}
