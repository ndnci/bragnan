import { describe, expect, it } from "vitest";
import {
  durationSeconds,
  groupStatus,
  layoutRun,
  type ActivityGraph,
  type ActivityStep,
} from "./activityGraph";

let n = 0;
function step(run_id: string, kind: string, extra: Partial<ActivityStep> = {}): ActivityStep {
  n += 1;
  return {
    id: `s${n}`,
    run_id,
    kind,
    status: "succeeded",
    title: kind,
    tokens_in: 0,
    tokens_out: 0,
    cost_micros: 0,
    created_at: "2026-01-01T00:00:00Z",
    ...extra,
  } as ActivityStep;
}

function run(id: string) {
  return { id } as ActivityGraph["run"];
}

describe("activity map", () => {
  it("groups repeated tool calls and leaves model steps out", () => {
    const steps = [
      step("r", "interpret"),
      step("r", "model"),
      step("r", "tool", { tool: "web.search" }),
      step("r", "tool", { tool: "web.search", status: "failed" }),
      step("r", "tool", { tool: "files.read" }),
      step("r", "respond"),
    ];
    const map = layoutRun({ run: run("r"), steps, helpers: [] });
    expect(map.nodes.map((x) => x.steps.length)).toEqual([1, 2, 1, 1]);
    expect(map.nodes.map((x) => x.row)).toEqual([0, 1, 2, 3]);
    expect(map.edges).toHaveLength(3);
    expect(groupStatus(map.nodes[1]?.steps ?? [])).toBe("failed");
  });

  it("puts each helper in its own column, level with its delegate step", () => {
    const first = step("r", "interpret");
    const delegate = step("r", "delegate");
    const done = step("r", "respond");
    const h1 = step("h", "tool", { tool: "web.fetch" });
    const h2 = step("h", "respond");
    const map = layoutRun({
      run: run("r"),
      steps: [first, delegate, h1, h2, done],
      helpers: [{ run: run("h"), from_step_id: delegate.id }],
    });
    expect(map.columns).toBe(2);
    const helperNodes = map.nodes.filter((x) => x.runId === "h");
    expect(helperNodes.map((x) => [x.column, x.row])).toEqual([
      [1, 1],
      [1, 2],
    ]);
    expect(map.edges.find((e) => e.delegation)).toMatchObject({ source: delegate.id, target: h1.id });
  });

  it("measures durations", () => {
    expect(
      durationSeconds({ started_at: "2026-01-01T00:00:00Z", finished_at: "2026-01-01T00:00:02.340Z" }),
    ).toBe(2.3);
    expect(durationSeconds({ started_at: "2026-01-01T00:00:00Z", finished_at: null })).toBeNull();
  });
});
