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

function run(id: string, status = "succeeded") {
  return { id, status } as ActivityGraph["run"];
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
    expect(map.nodes.map((x) => x.kind)).toEqual(["request", "interpret", "tool", "tool", "respond"]);
    expect(map.nodes.map((x) => x.steps.length)).toEqual([0, 1, 2, 1, 1]);
    expect(map.nodes.map((x) => x.row)).toEqual([0, 1, 2, 3, 4]);
    expect(map.edges).toHaveLength(4);
    expect(groupStatus(map.nodes[0]?.steps ?? [])).toBe("succeeded");
    expect(groupStatus(map.nodes[2]?.steps ?? [])).toBe("failed");
  });

  it("is never empty: a request answered without any action has its answer, one at work what it is doing", () => {
    const steps = [step("r", "model"), step("r", "model")];
    const seen = (status: string) =>
      layoutRun({ run: run("r", status), steps, helpers: [] }).nodes.map((x) => [x.kind, x.steps[0]?.id]);
    expect(seen("succeeded")).toEqual([
      ["request", undefined],
      ["respond", steps[1]?.id],
    ]);
    expect(seen("running").at(-1)?.[0]).toBe("model");
    expect(layoutRun({ run: run("r", "queued"), steps: [], helpers: [] }).nodes).toHaveLength(1);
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
      [1, 2],
      [1, 3],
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
