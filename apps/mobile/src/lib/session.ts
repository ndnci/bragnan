/**
 * This phone's session with one instance. Access tokens are short-lived; the refresh token works
 * once, and using one twice signs the phone out (the server takes it as a stolen token). So
 * refreshes are serialised here and the new pair is saved before anything uses it.
 */
import type { Instance, Instances, Tokens } from "./instances";

type Fetch = typeof fetch;

/** Refresh a little before expiry, so a request never starts with a token about to lapse. */
const EARLY_MS = 60_000;

export class SignedOut extends Error {
  constructor() {
    super("signed_out");
    this.name = "SignedOut";
  }
}

export class Session {
  private tokens: Tokens | null | undefined;
  private refreshing: Promise<string> | null = null;

  constructor(
    readonly instance: Instance,
    private readonly store: Instances,
    private readonly f: Fetch,
    /** Called once when the instance no longer accepts this phone. */
    private readonly onSignedOut: () => void,
    private readonly now: () => number = Date.now,
  ) {}

  private async load(): Promise<Tokens> {
    if (this.tokens === undefined) this.tokens = await this.store.tokens(this.instance.id);
    if (!this.tokens) throw new SignedOut();
    return this.tokens;
  }

  /** A valid access token, refreshed first when it is about to expire. */
  async accessToken(): Promise<string> {
    const t = await this.load();
    if (Date.parse(t.expiresAt) - this.now() > EARLY_MS) return t.token;
    return this.refresh(t.token);
  }

  /**
   * Swaps the refresh token for a new pair. Concurrent callers share one request; `stale` is the
   * access token that failed, so a caller that lost the race uses the newer token at once.
   */
  refresh(stale?: string): Promise<string> {
    if (this.refreshing) return this.refreshing;
    if (stale && this.tokens && this.tokens.token !== stale) return Promise.resolve(this.tokens.token);
    this.refreshing = this.doRefresh().finally(() => {
      this.refreshing = null;
    });
    return this.refreshing;
  }

  private async doRefresh(): Promise<string> {
    const current = await this.load();
    let r: Response;
    try {
      r = await this.f(`${this.instance.url}/api/v1/auth/refresh`, {
        method: "POST",
        headers: { "content-type": "application/json", accept: "application/json" },
        body: JSON.stringify({ refresh_token: current.refreshToken }),
      });
    } catch {
      // Offline: keep the tokens, the next request tries again.
      throw new TypeError("network");
    }
    if (r.status === 401 || r.status === 403) {
      await this.signOutLocally();
      throw new SignedOut();
    }
    if (!r.ok) throw new TypeError(`refresh ${r.status}`);
    const body = (await r.json()) as { token?: string; refresh_token?: string; expires_at?: string };
    if (!body.token || !body.refresh_token || !body.expires_at) throw new TypeError("refresh");
    const next: Tokens = { token: body.token, refreshToken: body.refresh_token, expiresAt: body.expires_at };
    await this.store.saveTokens(this.instance.id, next);
    this.tokens = next;
    return next.token;
  }

  /** Forgets the tokens on this phone (the instance already dropped them, or the person signs out). */
  async signOutLocally(): Promise<void> {
    const had = this.tokens !== null;
    this.tokens = null;
    await this.store.clearTokens(this.instance.id);
    if (had) this.onSignedOut();
  }

  /**
   * `fetch` for this instance: adds the access token, and on a 401 refreshes once and retries.
   * Accepts a `Request` (openapi-fetch) as well as a URL.
   */
  fetch: Fetch = async (input, init) => {
    const request = new Request(input, init);
    const send = async (token: string) => {
      const r = request.clone();
      r.headers.set("authorization", `Bearer ${token}`);
      return this.f(r);
    };
    const token = await this.accessToken();
    const first = await send(token);
    if (first.status !== 401) return first;
    return send(await this.refresh(token));
  };
}
