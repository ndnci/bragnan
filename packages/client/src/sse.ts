/**
 * Server-Sent Events over a streaming `fetch` (React Native has no EventSource): a parser for the
 * text/event-stream format, and a follower that reconnects with `Last-Event-ID`.
 */

export interface SseEvent {
  event: string;
  data: string;
  id: string | null;
}

/** Incremental parser: feed it text as it arrives, get complete events back. */
export class SseParser {
  private buffer = "";
  private event = "";
  private data: string[] = [];
  private id: string | null = null;
  /** The last `id:` seen, for reconnecting. */
  lastId: string | null = null;

  push(chunk: string): SseEvent[] {
    this.buffer += chunk;
    const out: SseEvent[] = [];
    let at: number;
    while ((at = this.buffer.search(/\r\n|\r|\n/)) >= 0) {
      // A carriage return at the very end may be the first half of CRLF: wait for the next chunk.
      if (this.buffer[at] === "\r" && at === this.buffer.length - 1) break;
      const line = this.buffer.slice(0, at);
      const sep = this.buffer.startsWith("\r\n", at) ? 2 : 1;
      this.buffer = this.buffer.slice(at + sep);
      if (line === "") {
        if (this.data.length > 0) {
          out.push({ event: this.event || "message", data: this.data.join("\n"), id: this.id });
        }
        this.event = "";
        this.data = [];
        continue;
      }
      if (line.startsWith(":")) continue;
      const colon = line.indexOf(":");
      const field = colon < 0 ? line : line.slice(0, colon);
      let value = colon < 0 ? "" : line.slice(colon + 1);
      if (value.startsWith(" ")) value = value.slice(1);
      if (field === "event") this.event = value;
      else if (field === "data") this.data.push(value);
      else if (field === "id" && !value.includes("\0")) {
        this.id = value;
        this.lastId = value;
      }
    }
    return out;
  }
}

/** A `fetch` whose response body can be read as it streams (`expo/fetch`). */
export type StreamingFetch = (
  url: string,
  init: { headers: Record<string, string>; signal: AbortSignal },
) => Promise<{ ok: boolean; status: number; body: ReadableStream<Uint8Array> | null }>;

/**
 * Follows `url` until `stop()` returns true or the signal aborts, reconnecting after network
 * errors (with growing pauses) from the last event received.
 */
export async function follow(
  url: string,
  headers: () => Promise<Record<string, string>>,
  onEvent: (e: SseEvent) => void,
  opts: {
    f: StreamingFetch;
    signal: AbortSignal;
    stop: () => boolean;
    /** Connected, the first time and after each cut. */
    opened?: () => void;
    sleep?: (ms: number) => Promise<void>;
  },
): Promise<void> {
  const sleep = opts.sleep ?? ((ms: number) => new Promise<void>((r) => setTimeout(r, ms)));
  const parser = new SseParser();
  let pause = 500;
  while (!opts.signal.aborted && !opts.stop()) {
    try {
      const h = await headers();
      if (parser.lastId) h["last-event-id"] = parser.lastId;
      const r = await opts.f(url, { headers: { ...h, accept: "text/event-stream" }, signal: opts.signal });
      if (r.status === 401 || r.status === 403 || r.status === 404) return;
      if (!r.ok || !r.body) throw new Error(`stream ${r.status}`);
      const reader = r.body.getReader();
      const decoder = new TextDecoder();
      pause = 500;
      opts.opened?.();
      for (;;) {
        const { value, done } = await reader.read();
        if (done) break;
        for (const e of parser.push(decoder.decode(value, { stream: true }))) onEvent(e);
        if (opts.stop()) {
          await reader.cancel().catch(() => undefined);
          return;
        }
      }
    } catch {
      if (opts.signal.aborted) return;
    }
    if (opts.stop() || opts.signal.aborted) return;
    await sleep(pause);
    pause = Math.min(pause * 2, 15_000);
  }
}
