"use client";

import { useEffect, useState } from "react";
import { useUi } from "./store";

export type RunPhase = "queued" | "running" | "succeeded" | "failed" | "cancelled";

export interface RunView {
  phase: RunPhase;
  /** Streamed text, replaced by the persisted message when it arrives. */
  text: string;
  error: { code: string; message: string } | null;
  model: string | null;
  tokens: number;
}

const terminal = new Set<RunPhase>(["succeeded", "failed", "cancelled"]);

/**
 * Follows a run over Server-Sent Events. The browser resumes automatically with `Last-Event-ID`
 * after network hiccups; persisted events are replayed by the server, streamed deltas are
 * ephemeral and superseded by the final `message.created` event. Mount it keyed by run id.
 */
export function useRunStream(runId: string): RunView {
  const [view, setView] = useState<RunView>({
    phase: "queued",
    text: "",
    error: null,
    model: null,
    tokens: 0,
  });
  const setPresence = useUi((s) => s.setPresence);

  useEffect(() => {
    const source = new EventSource(`/api/v1/runs/${runId}/events/stream`, { withCredentials: true });
    let streamed = false;
    let settle: ReturnType<typeof setTimeout> | undefined;
    setPresence("thinking");

    const parse = (e: MessageEvent<string>): Record<string, unknown> => {
      try {
        return JSON.parse(e.data) as Record<string, unknown>;
      } catch {
        return {};
      }
    };

    source.addEventListener("message.delta", (e) => {
      const text = (parse(e as MessageEvent<string>).text as string | undefined) ?? "";
      if (!text) return;
      if (!streamed) {
        streamed = true;
        setPresence("speaking");
      }
      setView((v) => ({ ...v, phase: "running", text: v.text + text }));
    });
    source.addEventListener("message.created", (e) => {
      const payload = (parse(e as MessageEvent<string>).payload ?? {}) as { content?: string };
      if (payload.content) setView((v) => ({ ...v, text: payload.content ?? v.text }));
    });
    source.addEventListener("usage", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        model?: string;
        tokens_in?: number;
        tokens_out?: number;
      };
      setView((v) => ({
        ...v,
        model: p.model ?? v.model,
        tokens: v.tokens + (p.tokens_in ?? 0) + (p.tokens_out ?? 0),
      }));
    });
    source.addEventListener("step.created", () => setPresence(streamed ? "speaking" : "thinking"));
    source.addEventListener("run.status", (e) => {
      const p = (parse(e as MessageEvent<string>).payload ?? {}) as {
        status?: RunPhase;
        error?: { code: string; message: string };
      };
      const phase = p.status;
      if (!phase) return;
      setView((v) => ({ ...v, phase, error: p.error ?? v.error }));
      if (terminal.has(phase)) {
        source.close();
        if (phase === "succeeded") {
          setPresence("success");
          settle = setTimeout(() => setPresence("idle"), 1600);
        } else if (phase === "failed") {
          setPresence("error");
        } else {
          setPresence("idle");
        }
      }
    });

    return () => {
      source.close();
      if (settle) clearTimeout(settle);
    };
  }, [runId, setPresence]);

  return view;
}

export function isTerminal(phase: RunPhase) {
  return terminal.has(phase);
}
