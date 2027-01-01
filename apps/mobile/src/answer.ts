import { useEffect, useState } from "react";
import { applyEvent, emptyRun, follow, isTerminal, type RunView } from "@bragnan/client";
import { useApp } from "./state";

/** A request read from its beginning, as it is now, and followed while it is at work. */
export function useAnswer(id: string): RunView | null {
  const { session, streaming } = useApp();
  const [read, setRead] = useState<{ id: string; view: RunView } | null>(null);
  useEffect(() => {
    if (!session) return;
    const ctl = new AbortController();
    let view = emptyRun;
    let soon: ReturnType<typeof setTimeout> | undefined;
    const show = () => {
      soon = undefined;
      setRead({ id, view });
    };
    void follow(
      `${session.instance.url}/api/v1/runs/${id}/events/stream`,
      async () => ({ authorization: `Bearer ${await session.accessToken()}` }),
      (e) => {
        view = applyEvent(view, e.event, e.data);
        // What it already did comes all at once: shown as it is now, not lived again.
        if (isTerminal(view.phase)) {
          clearTimeout(soon);
          show();
        } else soon ??= setTimeout(show, 200);
      },
      { f: streaming, signal: ctl.signal, stop: () => isTerminal(view.phase) },
    ).catch(() => undefined);
    return () => {
      ctl.abort();
      clearTimeout(soon);
    };
  }, [id, session, streaming]);
  return read?.id === id ? read.view : null;
}
