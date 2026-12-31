type Listener = (e: Event) => void;

const FIRST_WAIT = 1_000;
const LONGEST_WAIT = 15_000;

/**
 * Server-Sent Events that come back. A browser opens a stream again after a cut, but gives up for good
 * when a proxy answers in place of a server that restarts: this one tries again, from the last event read.
 */
export class LiveSource {
  private source: EventSource | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private wait = FIRST_WAIT;
  private lastId = "";
  private closed = false;
  private readonly listeners: [string, Listener][] = [];

  /**
   * `resumes`: the server gives what came after an event (`?after=`). `gone`: called when the browser gave up, before
   * each new try, for who can find out whether there is still something to follow.
   */
  constructor(
    private readonly url: string,
    private readonly resumes = false,
    private readonly gone?: () => void,
  ) {
    this.open();
  }

  addEventListener(type: string, listener: Listener): void {
    // The place is noted first: a listener may close the stream.
    const heard = (e: Event) => {
      this.lastId = (e as MessageEvent).lastEventId || this.lastId;
      listener(e);
    };
    this.listeners.push([type, heard]);
    this.source?.addEventListener(type, heard);
  }

  close(): void {
    this.closed = true;
    clearTimeout(this.timer);
    this.source?.close();
    this.source = null;
  }

  private open(): void {
    const from = this.resumes && this.lastId ? `?after=${encodeURIComponent(this.lastId)}` : "";
    const source = new EventSource(this.url + from, { withCredentials: true });
    this.source = source;
    source.onopen = () => {
      this.wait = FIRST_WAIT;
    };
    source.onerror = () => {
      if (source.readyState !== EventSource.CLOSED || this.closed) return;
      this.gone?.();
      if (this.closed) return;
      this.timer = setTimeout(() => this.open(), this.wait);
      this.wait = Math.min(this.wait * 2, LONGEST_WAIT);
    };
    for (const [type, listener] of this.listeners) source.addEventListener(type, listener);
  }
}
