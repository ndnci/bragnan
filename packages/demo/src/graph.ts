// What Activity says of a request sent in the demo: the recording has its events, and this tells
// them as the API would (its steps, its plan, its model), so that its details are not empty.

import { isItem, type Item } from "./contract";
import { blocks } from "./events";

interface Step extends Item {
  id: string;
}

/** The activity graph of a run, from its event stream. `blank` gives every field its empty value. */
export function graphOf(run: Item, events: string, blank: { run: Item; step: Item }): Item {
  const steps = new Map<string, Step>();
  let plan: unknown = null;
  let status = "queued";
  let error: Item | null = null;
  let model: string | null = null;
  let tokens = 0;
  let last = String(run.created_at ?? "");
  for (const b of blocks(events)) {
    let data: unknown;
    try {
      data = JSON.parse(b.data);
    } catch {
      continue;
    }
    if (!isItem(data) || !isItem(data.payload)) continue;
    const p = data.payload;
    const at = typeof data.created_at === "string" ? data.created_at : last;
    last = at;
    const step = typeof p.step_id === "string" ? steps.get(p.step_id) : undefined;
    if (b.type === "step.created" && typeof p.step_id === "string") {
      steps.set(p.step_id, {
        ...blank.step,
        id: p.step_id,
        run_id: run.id,
        kind: p.kind ?? "tool",
        title: p.title ?? "",
        tool: p.tool ?? null,
        model: p.model ?? null,
        status: p.status ?? "running",
        created_at: at,
        started_at: at,
      });
    } else if (b.type === "step.updated" && step) {
      const over = p.status !== "running" && p.status !== "waiting_user";
      Object.assign(step, {
        status: p.status ?? step.status,
        summary: p.summary ?? step.summary,
        ...(over && { finished_at: at }),
      });
    } else if (b.type === "usage") {
      const [read, written] = [Number(p.tokens_in ?? 0), Number(p.tokens_out ?? 0)];
      tokens += read + written;
      if (typeof p.model === "string") model = p.model;
      const of = typeof data.step_id === "string" ? steps.get(data.step_id) : undefined;
      if (of) Object.assign(of, { tokens_in: read, tokens_out: written });
    } else if (b.type === "plan.updated") plan = p.steps ?? null;
    else if (b.type === "run.status") {
      if (typeof p.status === "string") status = p.status;
      if (isItem(p.error)) error = p.error;
    }
  }
  return {
    run: {
      ...blank.run,
      id: run.id,
      conversation_id: run.conversation_id,
      title: run.question ?? "",
      trigger: "user",
      status,
      model,
      tokens,
      steps: steps.size,
      error_code: error?.code ?? null,
      error_message: error?.message ?? null,
      created_at: run.created_at,
      started_at: run.created_at,
      finished_at: ["succeeded", "failed", "cancelled"].includes(status) ? last : null,
    },
    plan,
    steps: [...steps.values()],
    helpers: [],
  };
}
