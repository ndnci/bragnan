/**
 * What a request looks like while the assistant works on it, built from the run's events (the same
 * events the web app follows): the streamed answer, the actions taken and the approvals asked.
 */

export type RunPhase =
  "queued" | "running" | "waiting_user" | "paused" | "succeeded" | "failed" | "cancelled";

export interface RunStep {
  id: string;
  title: string;
  status: string;
  summary: string | null;
}

export interface Approval {
  id: string;
  title: string;
  risk: "low" | "sensitive" | "critical";
  summary: string;
  canRemember: boolean;
  status: string;
}

export interface RunView {
  phase: RunPhase;
  text: string;
  steps: RunStep[];
  approvals: Approval[];
  error: string | null;
}

export const emptyRun: RunView = { phase: "queued", text: "", steps: [], approvals: [], error: null };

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
    return text ? { ...v, phase: v.phase === "queued" ? "running" : v.phase, text: v.text + text } : v;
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
      return { ...v, steps: [...v.steps, { id, title, status: str(p.status) ?? "running", summary: null }] };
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
            title: str(p.title) ?? str(p.tool) ?? "",
            risk,
            summary: str(p.summary) ?? "",
            canRemember: p.can_remember === true,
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
    case "run.status": {
      const phase = str(p.status) as RunPhase | undefined;
      if (!phase) return v;
      const error = (p.error ?? null) as { message?: string } | null;
      return { ...v, phase, error: error?.message ?? v.error };
    }
    default:
      return v;
  }
}
