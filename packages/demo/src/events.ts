// `EventSource` for the demo in a browser: the recorded streams, played in their time (play.ts).

import type { DemoApi } from "./api";
import { play } from "./play";

export function demoEventSource(api: DemoApi) {
  return class DemoEventSource extends EventTarget {
    static readonly CONNECTING = 0;
    static readonly OPEN = 1;
    static readonly CLOSED = 2;
    readonly CONNECTING = 0;
    readonly OPEN = 1;
    readonly CLOSED = 2;
    readyState = 0;
    readonly url: string;
    readonly withCredentials: boolean;
    onopen: ((e: Event) => void) | null = null;
    onmessage: ((e: MessageEvent) => void) | null = null;
    onerror: ((e: Event) => void) | null = null;
    private stop: (() => void) | null = null;

    constructor(url: string | URL, init?: EventSourceInit) {
      super();
      this.url = new URL(url, window.location.href).href;
      this.withCredentials = init?.withCredentials ?? false;
      setTimeout(() => this.open(), 0);
    }

    private fire(e: Event) {
      this.dispatchEvent(e);
      if (e.type === "open") this.onopen?.(e);
      else if (e.type === "error") this.onerror?.(e);
      else if (e.type === "message") this.onmessage?.(e as MessageEvent);
    }

    private open() {
      if (this.readyState === 2) return;
      this.stop = play(api, new URL(this.url), ({ id, type, data }) =>
        this.fire(new MessageEvent(type, { data, lastEventId: id })),
      );
      this.readyState = this.stop ? 1 : 2;
      this.fire(new Event(this.stop ? "open" : "error"));
    }

    close() {
      this.readyState = 2;
      this.stop?.();
    }
  };
}
