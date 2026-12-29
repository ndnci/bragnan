import { isPrivate, mayKeep, requestOf } from "./paths";
import type { Store } from "./store";

/** After this many days without being read again, a copy goes. */
export const KEPT_DAYS = 30;
const MOST_COPIES = 800;
/** A longer answer is not kept: the device has better to do with its room. */
const LONGEST = 2_000_000;
const DAY = 86_400_000;
const ME = "/api/v1/me";

/** The answer came from the copy of this device, read at this moment (milliseconds). */
export const KEPT_AT = "x-bragnan-kept-at";

/** Not an answer of Bragnan: nothing at all, or a proxy with nothing behind it. */
const isAway = (status: number) => status === 502 || status === 503 || status === 504;

const ownerOf = (me: unknown): string | null =>
  (me as { user?: { id?: string } } | null | undefined)?.user?.id ?? null;

/**
 * Reads the server first, and gives the copy of this device when nobody answers. Every read goes through here
 * (lib/api.ts): the screens do not know the difference, except that they are told since when it dates.
 */
export class Copies {
  constructor(
    private readonly store: Store,
    private readonly ask: (request: Request) => Promise<Response>,
    /** Whether this device keeps copies at all. */
    private readonly on: () => boolean,
    /** Told when an answer comes from here (its time), when this device has none, or when the server answers again (`null`). */
    private readonly tell: (at: number | "missing" | null) => void,
    private readonly now: () => number = Date.now,
  ) {}

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    if (request.method !== "GET" || !this.on() || !mayKeep(url.pathname)) return this.ask(request);
    const key = url.pathname + url.search;
    let answer: Response;
    try {
      answer = await this.ask(request);
    } catch (e) {
      // Given up by the screen that asked, not by the network.
      if (request.signal.aborted) throw e;
      const copy = await this.kept(key);
      if (!copy) throw e;
      return copy;
    }
    if (isAway(answer.status)) return (await this.kept(key)) ?? answer;
    this.tell(null);
    // Signed out, here or from elsewhere: nothing of this person stays.
    if (answer.status === 401 && key === ME) await this.forget();
    else if (answer.ok) void this.keep(key, answer.clone()).catch(() => undefined);
    return answer;
  }

  /** What was kept of an address, whatever the connection. */
  async read<T>(key: string): Promise<{ body: T; at: number } | undefined> {
    if (!this.on()) return undefined;
    const copy = await this.store.get(key).catch(() => undefined);
    return copy && this.now() - copy.at < KEPT_DAYS * DAY ? { body: copy.body as T, at: copy.at } : undefined;
  }

  /** Keeps what a screen made itself of several answers. */
  async write(key: string, body: unknown) {
    if (this.on()) await this.store.put({ key, at: this.now(), body });
  }

  async trim() {
    await this.store.trim(this.now() - KEPT_DAYS * DAY, MOST_COPIES);
  }

  async forget() {
    await this.store.clear().catch(() => undefined);
  }

  private async kept(key: string): Promise<Response | null> {
    const copy = await this.read(key);
    if (!copy) {
      this.tell("missing");
      return null;
    }
    this.tell(copy.at);
    return Response.json(copy.body, { headers: { [KEPT_AT]: String(copy.at) } });
  }

  private async keep(key: string, answer: Response) {
    if (!answer.headers.get("content-type")?.includes("json")) return;
    const text = await answer.text();
    if (text.length > LONGEST) return;
    const body: unknown = JSON.parse(text);
    if (isPrivate(body)) return;
    const request = requestOf(key);
    if (request && !(await this.store.get(request))) return;
    // Somebody else signed in without the other signing out: nothing of the first is shown to the second.
    if (key === ME && ownerOf((await this.store.get(ME))?.body) !== ownerOf(body)) await this.store.clear();
    await this.store.put({ key, at: this.now(), body });
  }
}
