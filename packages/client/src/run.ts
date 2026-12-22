/**
 * What a request looks like while the assistant works on it, built from the run's events (the same
 * events the web app follows): the streamed answer, the actions taken and the approvals asked.
 */

export type RunPhase =
  "queued" | "running" | "waiting_user" | "paused" | "succeeded" | "failed" | "cancelled";

export interface RunStep {
  id: string;
  /** The tool it uses, whose name the app says in the person's language; `title` is in English. */
  tool: string | null;
  title: string;
  status: string;
  summary: string | null;
}

export interface Approval {
  id: string;
  tool: string | null;
  title: string;
  risk: "low" | "sensitive" | "critical";
  summary: string;
  canRemember: boolean;
  /** The site it wants to open, which can be accepted for the rest of the request. */
  site: string | null;
  /** Why it asks although it may be allowed for good: what the request read could be steering it. */
  reason: string | null;
  status: string;
}

export interface RunView {
  phase: RunPhase;
  text: string;
  steps: RunStep[];
  approvals: Approval[];
  error: string | null;
  /**
   * The limit it waits at with what it found, while paused there (ADR-0098): `request_budget`,
   * `cost_unknown` (a budget that cannot be followed) and `time_limit` may be the person's own, the
   * others are the instance's.
   */
  limit: string | null;
}

export const emptyRun: RunView = {
  phase: "queued",
  text: "",
  steps: [],
  approvals: [],
  error: null,
  limit: null,
};

const terminal = new Set<RunPhase>(["succeeded", "failed", "cancelled"]);

export function isTerminal(phase: RunPhase): boolean {
  return terminal.has(phase);
}

type Payload = Record<string, unknown>;

function str(v: unknown): string | undefined {
  return typeof v === "string" ? v : undefined;
}

/** Applies one event (`event` name, `data` as sent by the server) to the view. */
export function applyEvent(v: RunView, event: string, data: string): RunView {
  let parsed: Payload;
  try {
    parsed = JSON.parse(data) as Payload;
  } catch {
    return v;
  }
  if (event === "message.delta") {
    const text = str(parsed.text) ?? "";
    if (!text) return v;
    // A piece to add, or all of it so far for somebody who comes in the middle of it.
    return {
      ...v,
      phase: v.phase === "queued" ? "running" : v.phase,
      text: parsed.whole === true ? text : v.text + text,
    };
  }
  const p = (parsed.payload ?? {}) as Payload;
  switch (event) {
    case "message.created": {
      // Instructions the person added while it worked do not replace the answer.
      if (p.role === "user") return v;
      const content = str(p.content);
      return content ? { ...v, text: content } : v;
    }
    case "step.created": {
      const id = str(p.step_id);
      if (!id || p.kind === "model" || v.steps.some((s) => s.id === id)) return v;
      const title = str(p.title) ?? str(p.tool) ?? "";
      const step = {
        id,
        tool: str(p.tool) ?? null,
        title,
        status: str(p.status) ?? "running",
        summary: null,
      };
      return { ...v, steps: [...v.steps, step] };
    }
    case "step.updated": {
      const id = str(p.step_id);
      if (!id) return v;
      return {
        ...v,
        steps: v.steps.map((s) =>
          s.id === id ? { ...s, status: str(p.status) ?? s.status, summary: str(p.summary) ?? s.summary } : s,
        ),
      };
    }
    case "approval.requested": {
      const id = str(p.approval_id);
      if (!id || v.approvals.some((a) => a.id === id)) return v;
      const risk = p.risk === "low" || p.risk === "critical" ? p.risk : "sensitive";
      return {
        ...v,
        approvals: [
          ...v.approvals,
          {
            id,
            tool: str(p.tool) ?? null,
            title: str(p.title) ?? str(p.tool) ?? "",
            risk,
            summary: str(p.summary) ?? "",
            canRemember: p.can_remember === true,
            site: str(p.site) ?? null,
            reason: str(p.reason) ?? null,
            status: "pending",
          },
        ],
      };
    }
    case "approval.resolved": {
      const id = str(p.approval_id);
      return {
        ...v,
        approvals: v.approvals.map((a) => (a.id === id ? { ...a, status: str(p.status) ?? a.status } : a)),
      };
    }
    case "run.choices":
      return p.limit === true ? { ...v, limit: str(p.reason) ?? null } : v;
    case "run.status": {
      const phase = str(p.status) as RunPhase | undefined;
      if (!phase) return v;
      const error = (p.error ?? null) as { message?: string } | null;
      // Going on again, or over: it no longer waits at a limit.
      return { ...v, phase, error: error?.message ?? v.error, limit: phase === "paused" ? v.limit : null };
    }
    default:
      return v;
  }
}
