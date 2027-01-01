// The demo without a browser, for the phone app: the API's answers, and a `fetch` whose body plays
// a recorded stream. Nothing here reads the page, and nothing is asked of a network.

import type { DemoApi } from "./api";
import { play } from "./play";
import type { DemoData } from "./types";

export { DemoApi, type DemoOptions } from "./api";
export type { ApiDocument } from "./contract";
export type { StartTexts } from "./starts";
export type { AccountName, DemoData, DemoEvent } from "./types";
export * from "./words";

/** The recorded requests the demo can answer. */
export function suggestions(data: DemoData): string[] {
  return data.runs.map((r) => r.request);
}

export function isDemoData(v: unknown): v is DemoData {
  const d = v as Partial<DemoData> | null;
  return (
    !!d &&
    d.version === 1 &&
    typeof d.recordedAt === "string" &&
    !!d.accounts?.fresh?.responses &&
    !!d.accounts.lived?.responses &&
    Array.isArray(d.runs)
  );
}

/** Answers what an app asks its instance with `fetch`. */
export function demoFetch(api: DemoApi): typeof fetch {
  return async (input, init) => {
    const request = new Request(input, init);
    const reads = request.method === "GET" || request.method === "HEAD";
    return api.handle(request.method, new URL(request.url), reads ? null : await request.text());
  };
}

/** Answers the streams an app follows with a `fetch` read as it arrives. */
export function demoStreaming(api: DemoApi) {
  return async (url: string, { signal }: { signal: AbortSignal }) => {
    const encoder = new TextEncoder();
    const playing: { stop: (() => void) | null } = { stop: null };
    /** Whether something was still playing. */
    const end = () => {
      const was = playing.stop;
      playing.stop = null;
      was?.();
      return was !== null;
    };
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        playing.stop = play(api, new URL(url), ({ id, type, data }) =>
          controller.enqueue(
            encoder.encode(`${id && `id: ${id}\n`}event: ${type}\n${data.replace(/^/gm, "data: ")}\n\n`),
          ),
        );
        signal.addEventListener("abort", () => {
          if (end()) controller.close();
        });
      },
      cancel: () => void end(),
    });
    return playing.stop ? { ok: true, status: 200, body } : { ok: false, status: 404, body: null };
  };
}
