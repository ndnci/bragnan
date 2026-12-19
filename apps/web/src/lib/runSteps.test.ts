import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { currentStage, doing, PLAN_ICONS, stagesOf } from "./runSteps";
import type { PlanStep, RunStep, RunView } from "./runStream";

const step = (id: string, tool: string | null, status = "succeeded", kind = "tool"): RunStep => ({
  id,
  kind,
  title: tool ?? "Helper",
  tool,
  status,
  summary: null,
  subject: null,
});
const plan = (...status: PlanStep["status"][]): PlanStep[] =>
  status.map((s, i) => ({ title: `Step ${i + 1}`, status: s }));
const view = (v: Partial<RunView> = {}) => ({
  phase: "running" as const,
  steps: [],
  plan: [],
  approvals: [],
  text: "",
  ...v,
});
const states = (v: Partial<RunView>) => stagesOf(view(v)).map((s) => s.state);
const approval = (status: string) => [{ status } as RunView["approvals"][number]];

describe("the steps of a request", () => {
  it("starts by understanding it, then answers", () => {
    expect(states({ phase: "queued" })).toEqual(["now", "todo"]);
    expect(states({ phase: "running" })).toEqual(["now", "todo"]);
    expect(states({ text: "Hello" })).toEqual(["done", "now"]);
    expect(states({ phase: "succeeded", text: "Hello" })).toEqual(["done", "done"]);
  });

  it("makes one step of the actions that follow each other on a subject", () => {
    const steps = [
      step("a", "calendar_list_events"),
      step("b", "calendar_find_free_time"),
      step("c", "mail_search", "running"),
    ];
    const stages = stagesOf(view({ steps }));
    expect(stages.map((s) => s.id)).toEqual(["understand", "a", "c", "answer"]);
    expect(stages.map((s) => s.state)).toEqual(["done", "done", "now", "todo"]);
    expect(stages[1]!.from).toMatchObject({ kind: "actions", group: "calendar", steps: steps.slice(0, 2) });
    // Between two actions it is on its way to the answer.
    expect(states({ steps: steps.slice(0, 2) })).toEqual(["done", "done", "now"]);
  });

  it("names the tools of apps and the helpers apart, and leaves out how it works", () => {
    const steps = [
      step("p", "update_plan"),
      step("f", "find_tools"),
      step("x", "org.example.weather__today"),
      step("h", null, "running", "subagent"),
    ];
    expect(
      stagesOf(view({ steps })).flatMap((s) => (s.from.kind === "actions" ? [s.from.group] : [])),
    ).toEqual(["installed", "helper"]);
  });

  it("follows the plan when there is one, whatever the actions", () => {
    const steps = [step("a", "mail_search", "running")];
    expect(states({ plan: plan("done", "in_progress", "pending"), steps })).toEqual([
      "done",
      "done",
      "now",
      "todo",
      "todo",
    ]);
    // Nothing under way: the next one to do.
    expect(states({ plan: plan("done", "pending") })).toEqual(["done", "done", "now", "todo"]);
    expect(states({ plan: plan("done", "done"), text: "So" })).toEqual(["done", "done", "done", "now"]);
  });

  it("takes a plan that changes on the way", () => {
    const before = stagesOf(view({ plan: plan("in_progress", "pending") }));
    const after = stagesOf(view({ plan: plan("done", "in_progress", "pending") }));
    expect(after.slice(0, 3).map((s) => s.id)).toEqual(before.slice(0, 3).map((s) => s.id));
    expect(after).toHaveLength(before.length + 1);
  });

  it("says where it waits for the person, stands still, failed or was stopped", () => {
    const steps = [step("a", "mail_send", "waiting_user")];
    expect(states({ phase: "waiting_user", steps, approvals: approval("pending") })).toEqual([
      "done",
      "waiting",
      "todo",
    ]);
    expect(states({ steps: [step("a", "mail_send", "running")], approvals: approval("approved") })).toEqual([
      "done",
      "now",
      "todo",
    ]);
    const going = plan("done", "in_progress", "pending");
    expect(states({ phase: "paused", plan: going })[2]).toBe("paused");
    expect(states({ phase: "failed", plan: going })[2]).toBe("failed");
    expect(states({ phase: "cancelled", plan: going })[2]).toBe("stopped");
    expect(states({ phase: "failed" })).toEqual(["failed", "todo"]);
  });

  it("does not call done a step of the plan that was never reached", () => {
    expect(
      states({ phase: "succeeded", plan: plan("done", "in_progress", "pending"), text: "Done" }),
    ).toEqual(["done", "done", "done", "todo", "done"]);
  });

  it("keeps to twelve steps as to two", () => {
    const long = plan(...(Array.from({ length: 12 }, (_, i) => (i < 7 ? "done" : "pending")) as "done"[]));
    const stages = stagesOf(view({ plan: long }));
    expect(stages).toHaveLength(14);
    expect(currentStage(stages)).toBe(8);
  });

  it("ignores an icon it does not know", () => {
    const [, first, second] = stagesOf(
      view({
        plan: [
          { title: "Look", status: "pending", icon: "search" },
          { title: "Dance", status: "pending", icon: "dance" },
        ],
      }),
    );
    expect(first!.from).toMatchObject({ icon: "search" });
    expect(second!.from).toMatchObject({ icon: null });
  });
});

describe("the step to look at", () => {
  it("is the one under way, or the end", () => {
    expect(currentStage(stagesOf(view({ phase: "queued" })))).toBe(0);
    expect(currentStage(stagesOf(view({ phase: "succeeded", text: "Hi" })))).toBe(1);
  });
  it("and what it does is the last action still running", () => {
    expect(doing([step("a", "recall"), step("b", "mail_search", "running")])?.id).toBe("b");
    expect(doing([step("a", "recall"), step("p", "update_plan", "running")])).toBeNull();
  });
});

it("knows the icons the agent may choose", () => {
  const rust = readFileSync(join(__dirname, "../../../../crates/agent/src/tools/builtin.rs"), "utf8");
  const list = /PLAN_ICONS[^=]*=\s*&\[([^\]]*)\]/.exec(rust)?.[1] ?? "";
  expect([...list.matchAll(/"([a-z]+)"/g)].map((m) => m[1])).toEqual([...PLAN_ICONS]);
});
