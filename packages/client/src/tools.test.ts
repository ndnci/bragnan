import { expect, it } from "vitest";
import { stagesOf } from "./stages";
import { subjectOf } from "./tools";

// That each tool of the catalogs has a subject is checked by apps/web/src/lib/tools.test.ts.
it("says what an action is about", () => {
  expect(subjectOf({ kind: "tool", tool: "web_search" })).toBe("web");
  expect(subjectOf({ kind: "tool", tool: "weather__forecast" })).toBe("installed");
  expect(subjectOf({ kind: "agent", tool: null })).toBe("helper");
});

it("makes one step of the actions that follow each other on one subject", () => {
  const did = (id: string, tool: string) => ({ id, kind: "tool", tool, status: "succeeded" });
  const steps = [did("a", "web_search"), did("b", "web_read"), did("c", "create_task")];
  const stages = stagesOf({ phase: "running", steps, plan: [], approvals: [], text: "" }, subjectOf);
  expect(stages.map((s) => (s.from.kind === "actions" ? s.from.group : s.from.kind))).toEqual([
    "understand",
    "web",
    "tasks",
    "answer",
  ]);
});
