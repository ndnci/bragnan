import { describe, expect, it } from "vitest";
import {
  applyEvent,
  approvalBatches,
  emptyRun,
  isTerminal,
  presenceOf,
  withoutChoices,
  type RunView,
} from "./run";
import { follow, SseParser, type StreamingFetch } from "./sse";

describe("server-sent events", () => {
  it("parses events split anywhere, with ids, comments and multi-line data", () => {
    const p = new SseParser();
    const text =
      ': keep-alive\n\nid: 7\nevent: step.created\ndata: {"a":\ndata: 1}\n\nevent: message.delta\r\ndata: {"text":"Hi"}\r\n\r\n';
    const out = [];
    for (const ch of text) out.push(...p.push(ch));
    expect(out).toEqual([
      { event: "step.created", data: '{"a":\n1}', id: "7" },
      { event: "message.delta", data: '{"text":"Hi"}', id: "7" },
    ]);
    expect(p.lastId).toBe("7");
  });

  it("reconnects from the last event after the stream breaks", async () => {
    const enc = new TextEncoder();
    const asked: (string | undefined)[] = [];
    let call = 0;
    const f: StreamingFetch = async (_url, init) => {
      asked.push(init.headers["last-event-id"]);
      call++;
      const chunks =
        call === 1
          ? ['id: 1\nevent: run.status\ndata: {"payload":{"status":"running"}}\n\n']
          : ['id: 2\nevent: run.status\ndata: {"payload":{"status":"succeeded"}}\n\n'];
      // The first connection delivers one event, then breaks.
      let sent = false;
      const first = call === 1;
      const body = new ReadableStream<Uint8Array>({
        pull(c) {
          if (!sent) {
            sent = true;
            for (const x of chunks) c.enqueue(enc.encode(x));
          } else if (first) c.error(new Error("dropped"));
          else c.close();
        },
      });
      return { ok: true, status: 200, body };
    };
    let view = emptyRun;
    await follow(
      "https://x/stream",
      async () => ({ authorization: "Bearer t" }),
      (e) => {
        view = applyEvent(view, e.event, e.data);
      },
      {
        f,
        signal: new AbortController().signal,
        stop: () => isTerminal(view.phase),
        sleep: async () => undefined,
      },
    );
    expect(asked).toEqual([undefined, "1"]);
    expect(view.phase).toBe("succeeded");
  });
});

describe("run view", () => {
  it("says where a request was filed by itself, and what undoes it", () => {
    const at = (payload: unknown) =>
      applyEvent(emptyRun, "context.routed", JSON.stringify({ payload })).filed;
    expect(at({ title: "Car" })).toBeNull();
    expect(at({ title: "Car", from: { id: "h", title: "Holidays" }, created: false })).toEqual({
      title: "Car",
      what: "moved",
      action: { kind: "putBack", to: "h", title: "Holidays" },
    });
    expect(at({ title: "Car", apart: "Tyres", asked_new: true })?.action).toEqual({
      kind: "keepApart",
      to: { title: "Tyres" },
    });
    const proposed = { context_id: "c", title: "Car" };
    expect(at({ context_id: "h", title: "Holidays", proposed })).toMatchObject({
      what: "looksLike",
      title: "Car",
      stay: "h",
    });
    // Filed as the person had done with a close one.
    expect(at({ title: "Car", apart: "Tyres", learned: true })?.learned).toBe(true);
  });

  it("has no answer yet when all that came is a line break", () => {
    const delta = (v: typeof emptyRun, text: string, whole?: boolean) =>
      applyEvent(v, "message.delta", JSON.stringify({ text, whole }));
    expect(delta(emptyRun, "\n\n").text).toBe("");
    expect(delta(emptyRun, " \n", true).text).toBe("");
    const blank = JSON.stringify({ payload: { role: "agent", content: "\n\n" } });
    expect(applyEvent(emptyRun, "message.created", blank).text).toBe("");
    // Between two words, it is part of what is written.
    expect(delta(delta(delta(emptyRun, "Hello"), "\n\n"), "world").text).toBe("Hello\n\nworld");
  });

  it("streams the answer, lists actions and approvals, and ends with the saved message", () => {
    const ev = (name: string, payload: unknown) => JSON.stringify({ payload });
    let v = emptyRun;
    v = applyEvent(v, "message.delta", JSON.stringify({ text: "Hel" }));
    v = applyEvent(v, "message.delta", JSON.stringify({ text: "lo" }));
    expect(v.text).toBe("Hello");
    // Coming back in the middle of it: all of it so far, not once more after what is shown.
    v = applyEvent(v, "message.delta", JSON.stringify({ text: "Hello", whole: true }));
    expect(v.text).toBe("Hello");
    v = applyEvent(v, "step.created", ev("", { step_id: "m", kind: "model" }));
    v = applyEvent(
      v,
      "step.created",
      ev("", { step_id: "s1", kind: "tool", tool: "create_task", title: "Add a task" }),
    );
    v = applyEvent(
      v,
      "step.updated",
      ev("", { step_id: "s1", status: "succeeded", summary: "Added “Milk”" }),
    );
    expect(v.steps).toEqual([
      {
        id: "s1",
        kind: "tool",
        tool: "create_task",
        title: "Add a task",
        status: "succeeded",
        summary: "Added “Milk”",
        blocked: null,
        since: null,
        trap: null,
      },
    ]);
    // What the step made, when it says so: its card is shown under the answer
    const made = applyEvent(v, "step.updated", ev("", { step_id: "s1", subject: { kind: "api", id: "c1" } }));
    expect(made.steps[0]).toMatchObject({
      status: "succeeded",
      subject: { kind: "api", id: "c1" },
    });
    v = applyEvent(
      v,
      "approval.requested",
      ev("", {
        approval_id: "a1",
        tool: "send_email",
        title: "Send an email",
        risk: "critical",
        summary: "To Bob",
        can_remember: false,
        reason: "outside_content",
        reasonDetail: null,
      }),
    );
    for (const id of ["a2", "a3"])
      v = applyEvent(v, "approval.requested", ev("", { approval_id: id, batch_id: "a2", title: "Open" }));
    expect(approvalBatches(v.approvals).map((b) => b.map((a) => a.id))).toEqual([["a1"], ["a2", "a3"]]);
    v = applyEvent(v, "approval.resolved", ev("", { approval_id: "a2", status: "approved" }));
    expect(approvalBatches(v.approvals).map((b) => b.map((a) => a.id))).toEqual([["a1"], ["a2"], ["a3"]]);
    v = applyEvent(v, "approval.resolved", ev("", { approval_id: "a1", status: "approved" }));
    expect(v.approvals[0]).toMatchObject({
      id: "a1",
      tool: "send_email",
      risk: "critical",
      reason: "outside_content",
      status: "approved",
    });
    v = applyEvent(v, "message.created", ev("", { role: "user", content: "also this" }));
    expect(v.text).toBe("Hello");
    v = applyEvent(v, "message.created", ev("", { role: "assistant", content: "Hello, done." }));
    v = applyEvent(v, "run.status", ev("", { status: "succeeded" }));
    expect(v.text).toBe("Hello, done.");
    expect(isTerminal(v.phase)).toBe(true);
    expect(applyEvent(v, "run.status", "not json")).toBe(v);
  });

  it("follows the plan, and what the request was asked meanwhile", () => {
    const at = (v: RunView, name: string, payload: unknown) =>
      applyEvent(v, name, JSON.stringify({ payload }));
    const plan = [{ title: "Look at the garden", status: "in_progress", icon: "search" }];
    let v = at(emptyRun, "plan.updated", { steps: plan });
    expect(v.plan).toEqual(plan);
    expect(at(v, "plan.updated", {})).toBe(v);
    v = at(v, "run.status", { status: "running", pause_requested: true });
    expect(v).toMatchObject({ pausing: true, stopping: false });
    // Another word on the same run does not forget it; the pause itself ends it.
    expect(at(v, "run.status", { status: "running" }).pausing).toBe(true);
    expect(at(v, "run.status", { status: "paused" }).pausing).toBe(false);
    v = at(v, "run.status", { status: "running", conclude: true, cancel_requested: true });
    expect(v).toMatchObject({ concluding: true, stopping: true });
    expect(at(v, "run.status", { status: "cancelled" })).toMatchObject({
      concluding: false,
      stopping: false,
    });
  });

  it("knows the limit a request waits at, until it goes on", () => {
    const ev = (payload: unknown) => JSON.stringify({ payload });
    let v = applyEvent(emptyRun, "run.choices", ev({ reason: "max_steps", choices: ["Go on"] }));
    // Choices at the end of an answer are no limit.
    expect(v.limit).toBeNull();
    v = applyEvent(v, "run.choices", ev({ reason: "request_budget", choices: [], limit: true }));
    v = applyEvent(v, "run.status", ev({ status: "paused" }));
    expect(v).toMatchObject({ phase: "paused", limit: "request_budget" });
    v = applyEvent(v, "run.status", ev({ status: "queued" }));
    expect(v.limit).toBeNull();
  });
});

describe("what the sphere shows of a request", () => {
  const after = (...events: [name: string, payload: Record<string, unknown>][]) =>
    presenceOf(
      events.reduce(
        (v, [name, payload]) =>
          applyEvent(v, name, JSON.stringify(name === "message.delta" ? payload : { payload })),
        emptyRun,
      ),
    );
  const step = ["step.created", { step_id: "s", tool: "recall", status: "running" }] as const;
  const asks = ["approval.requested", { approval_id: "a", tool: "send_email" }] as const;

  it("thinks, works, then speaks", () => {
    expect(after()).toBe("thinking");
    expect(after([...step])).toBe("working");
    expect(after([...step], ["step.updated", { step_id: "s", status: "succeeded" }])).toBe("thinking");
    expect(after(["message.delta", { text: "Hello" }])).toBe("speaking");
  });

  it("waits for a decision before anything else", () => {
    expect(after([...step], [...asks])).toBe("waitingConfirmation");
    expect(after([...step], [...asks], ["approval.resolved", { approval_id: "a", status: "approved" }])).toBe(
      "working",
    );
    expect(after(["run.status", { status: "waiting_user" }])).toBe("waitingConfirmation");
  });

  it("says how it ended", () => {
    expect(after(["run.status", { status: "succeeded" }])).toBe("success");
    expect(after(["run.status", { status: "failed" }])).toBe("error");
    expect(after([...step], ["run.status", { status: "cancelled" }])).toBe("idle");
    expect(after(["run.status", { status: "paused" }])).toBe("idle");
  });

  it("waits for the person at a limit, whatever comes of its text after that", () => {
    expect(
      after(
        ["run.status", { status: "running" }],
        ["run.choices", { reason: "max_steps", choices: [], limit: true }],
        ["run.status", { status: "paused", limit: "max_steps" }],
        ["message.delta", { text: "So far", whole: true }],
      ),
    ).toBe("waitingConfirmation");
  });
});

describe("an answer that asks how to go on", () => {
  const choices = ["In the shared space", "Forget it"];
  const asked = "Where are your tasks?";

  it("leaves out the list at its end, shown as buttons", () => {
    expect(withoutChoices(`${asked}\n\n1. In the shared space\n2. Forget it`, choices)).toBe(asked);
  });

  it("keeps everything else", () => {
    const own = `${asked}\n\n1. In the shared space\n2. Another one`;
    expect(withoutChoices(own, choices)).toBe(own);
    expect(withoutChoices(asked, [])).toBe(asked);
  });

  it("offers its choices until it goes on", () => {
    const say = (view: RunView, kind: string, payload: unknown) =>
      applyEvent(view, kind, JSON.stringify({ payload }));
    const asks = say(emptyRun, "run.choices", { reason: "loop_detected", choices });
    expect(say(asks, "run.status", { status: "succeeded" }).choices).toEqual(choices);
    expect(say(asks, "run.status", { status: "queued" }).choices).toBeNull();
    // Stopped without a choice of its own: only going on is offered.
    expect(say(emptyRun, "run.choices", { reason: "max_steps", limit: true })).toMatchObject({
      choices: [],
      limit: "max_steps",
    });
    expect(emptyRun.choices).toBeNull();
  });
});
