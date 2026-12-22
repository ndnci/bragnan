import { expect, it } from "vitest";
import { graphOf, helpersOf } from "./graph";

const event = (type: string, payload: unknown, at: string, step_id: string | null = null) =>
  `event: ${type}\ndata: ${JSON.stringify({ payload, created_at: at, step_id })}\n\n`;

it("tells a request's events as Activity does", () => {
  const events = [
    event("run.status", { status: "running" }, "t1"),
    event("plan.updated", { steps: [{ title: "Look", status: "done" }] }, "t2"),
    event("step.created", { step_id: "s", kind: "tool", tool: "recall", title: "Recall" }, "t3"),
    event("usage", { model: "m", tokens_in: 10, tokens_out: 5 }, "t4", "s"),
    event("step.updated", { step_id: "s", status: "succeeded", summary: "Found." }, "t5"),
    event("run.status", { status: "succeeded" }, "t6"),
  ].join("");
  const run = { id: "r", conversation_id: "c", question: "Where?", created_at: "t0" };
  const graph = graphOf(run, events, { run: { helpers: 0 }, step: { cost_micros: 0 } });
  expect(graph).toMatchObject({
    run: {
      id: "r",
      title: "Where?",
      status: "succeeded",
      model: "m",
      tokens: 15,
      steps: 1,
      finished_at: "t6",
    },
    plan: [{ title: "Look", status: "done" }],
    steps: [
      {
        id: "s",
        run_id: "r",
        tool: "recall",
        status: "succeeded",
        summary: "Found.",
        finished_at: "t5",
        tokens_in: 10,
        cost_micros: 0,
      },
    ],
  });
});

it("tells the helpers of a request from what Activity says of it", () => {
  const helper = { status: "succeeded", tokens: 900, steps: 2, created_at: "2026-12-22T10:00:05Z" };
  const activity = {
    helpers: [
      { ...helper, id: "b", title: "Prices", finished_at: "2026-12-22T10:00:35Z" },
      { ...helper, id: "a", title: "Trains", status: "running", created_at: "2026-12-22T10:00:01Z" },
    ],
  };
  const told = helpersOf(activity, { tool: null, doing: null });

  expect(told.totals).toEqual({
    all: 2,
    working: 1,
    waiting: 0,
    done: 1,
    failed: 0,
    tokens: 1800,
    cost_micros: 0,
  });
  expect(told.helpers).toMatchObject([
    { id: "a", number: 1, goal: "Trains", tool: null, elapsed_ms: 0 },
    { id: "b", number: 2, goal: "Prices", actions: 2, elapsed_ms: 30_000 },
  ]);
  // A request sent in the demo has only its own steps.
  const steps = [{ id: "s", tool: "delegate", title: "Look", status: "succeeded", created_at: "t" }];
  expect(helpersOf({ helpers: [], steps }, {}).helpers).toMatchObject([{ id: "s", goal: "Look" }]);
});
