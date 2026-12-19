import { expect, it } from "vitest";
import { graphOf } from "./graph";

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
