import type { Schemas } from "@bragnan/sdk";

export type ActivityGraph = Schemas["ActivityGraph"];
export type ActivityStep = Schemas["ActivityStep"];
export type ActivityRun = Schemas["ActivityRun"];

/** One box of the map: what was asked, a step, or several consecutive calls of the same tool. */
export interface MapNode {
  id: string;
  runId: string;
  /** The kind of its steps; `request` for what was asked, which has none, and `respond` for the answer. */
  kind: string;
  /** 0 for the run itself, then one column per helper in creation order. */
  column: number;
  /** Row in the column; a helper starts on the row of the step that delegated to it. */
  row: number;
  steps: ActivityStep[];
}

export interface MapEdge {
  id: string;
  source: string;
  target: string;
  /** The edge from a delegate step to the helper it started. */
  delegation: boolean;
}

export interface RunMap {
  nodes: MapNode[];
  edges: MapEdge[];
  columns: number;
}

/** Status shown for a group: the most telling status among its steps. */
export function groupStatus(steps: ActivityStep[]): string {
  const order = [
    "failed",
    "uncertain",
    "waiting_user",
    "running",
    "paused",
    "pending",
    "cancelled",
    "succeeded",
  ];
  for (const s of order) if (steps.some((x) => x.status === s)) return s;
  // What was asked has no step: it is there from the start.
  return steps[0]?.status ?? "succeeded";
}

/** Consecutive tool steps of one run calling the same tool become one node. */
export function groupSteps(steps: ActivityStep[]): ActivityStep[][] {
  const groups: ActivityStep[][] = [];
  for (const s of steps) {
    const last = groups.at(-1);
    const prev = last?.at(-1);
    if (last && prev && s.kind === "tool" && prev.kind === "tool" && s.tool && s.tool === prev.tool) {
      last.push(s);
    } else {
      groups.push([s]);
    }
  }
  return groups;
}

/**
 * Lays a run out deterministically: what was asked, then its steps, go down column 0, each helper gets the next
 * column and starts level with the delegate step that started it. Model steps are left out of the map (they are
 * the agent thinking between actions; the timeline still lists them), but for the last step of a run: the answer
 * once it is given, or what it is doing now.
 */
export function layoutRun(graph: ActivityGraph): RunMap {
  const runs = [graph.run.id, ...graph.helpers.map((h) => h.run.id)];
  const nodes: MapNode[] = [];
  const edges: MapEdge[] = [];
  const nodeOfStep = new Map<string, string>();
  const rowOfNode = new Map<string, number>();

  runs.forEach((runId, column) => {
    const helper = graph.helpers.find((h) => h.run.id === runId);
    const from = helper?.from_step_id ? nodeOfStep.get(helper.from_step_id) : undefined;
    let row = from !== undefined ? (rowOfNode.get(from) ?? 0) : 0;
    const own = graph.steps.filter((s) => s.run_id === runId);
    const last = own.at(-1);
    const steps = own.filter((s) => s.kind !== "model" || s === last);
    const status = (helper?.run ?? graph.run).status;
    let previous: string | undefined;
    if (!helper) {
      previous = `${runId}:asked`;
      nodes.push({ id: previous, runId, kind: "request", column, row, steps: [] });
      row += 1;
    }
    for (const group of groupSteps(steps)) {
      const first = group[0];
      if (!first) continue;
      const id = first.id;
      const kind = first.kind === "model" && status === "succeeded" ? "respond" : first.kind;
      nodes.push({ id, runId, kind, column, row, steps: group });
      rowOfNode.set(id, row);
      for (const s of group) nodeOfStep.set(s.id, id);
      if (previous) edges.push({ id: `${previous}-${id}`, source: previous, target: id, delegation: false });
      else if (from) edges.push({ id: `${from}-${id}`, source: from, target: id, delegation: true });
      previous = id;
      row += 1;
    }
  });
  return { nodes, edges, columns: runs.length };
}

/** Seconds between two timestamps, or null when the step has not started or finished. */
export function durationSeconds(step: Pick<ActivityStep, "started_at" | "finished_at">): number | null {
  if (!step.started_at || !step.finished_at) return null;
  const ms = Date.parse(step.finished_at) - Date.parse(step.started_at);
  return Number.isFinite(ms) && ms >= 0 ? Math.round(ms / 100) / 10 : null;
}

/** A run that may still change. */
export function isLive(status: string): boolean {
  return status === "queued" || status === "running" || status === "waiting_user" || status === "paused";
}
