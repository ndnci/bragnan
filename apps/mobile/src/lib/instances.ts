/**
 * The instances this phone is paired with, and each one's tokens. Everything is kept in the
 * platform's secure storage (Keychain, Keystore) through a small key-value interface, so the
 * logic is testable without a device.
 */

export interface KeyValueStore {
  get(key: string): Promise<string | null>;
  set(key: string, value: string): Promise<void>;
  remove(key: string): Promise<void>;
}

export interface Instance {
  /** `instance_id` from the signed discovery document. */
  id: string;
  /** Base URL the phone talks to, without a trailing slash. */
  url: string;
  /** `SHA256:…` of the instance key, pinned at pairing: later documents must match it. */
  fingerprint: string;
  /** Shown in the instance list (the host, until the person renames it). */
  name: string;
  /** ISO time of the pairing. */
  pairedAt: string;
  /** This phone registered for content-free notifications from the instance. */
  push?: boolean;
}

export interface Tokens {
  /** Short-lived access token (Bearer). */
  token: string;
  /** ISO expiry of `token`. */
  expiresAt: string;
  /** Single-use refresh token: replaced by every refresh. */
  refreshToken: string;
}

const LIST = "bragnan.instances";
const ACTIVE = "bragnan.active";
const tokensKey = (id: string) => `bragnan.tokens.${id}`;

function parse<T>(raw: string | null, fallback: T): T {
  if (!raw) return fallback;
  try {
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function validTokens(t: Partial<Tokens> | null): t is Tokens {
  return (
    !!t &&
    typeof t.token === "string" &&
    typeof t.refreshToken === "string" &&
    typeof t.expiresAt === "string"
  );
}

export class Instances {
  constructor(private readonly store: KeyValueStore) {}

  async list(): Promise<Instance[]> {
    const list = parse<Instance[]>(await this.store.get(LIST), []);
    return Array.isArray(list) ? list : [];
  }

  async get(id: string): Promise<Instance | undefined> {
    return (await this.list()).find((i) => i.id === id);
  }

  /** The instance in use: the chosen one if it is still paired, otherwise the first. */
  async active(): Promise<Instance | undefined> {
    const list = await this.list();
    const id = await this.store.get(ACTIVE);
    return list.find((i) => i.id === id) ?? list[0];
  }

  async setActive(id: string): Promise<void> {
    await this.store.set(ACTIVE, id);
  }

  /** Adds or replaces an instance (pairing again replaces its tokens) and makes it active. */
  async add(instance: Instance, tokens: Tokens): Promise<void> {
    await this.saveTokens(instance.id, tokens);
    const list = (await this.list()).filter((i) => i.id !== instance.id);
    await this.store.set(LIST, JSON.stringify([...list, instance]));
    await this.setActive(instance.id);
  }

  async update(id: string, change: Partial<Pick<Instance, "url" | "name" | "push">>): Promise<void> {
    const list = await this.list();
    await this.store.set(LIST, JSON.stringify(list.map((i) => (i.id === id ? { ...i, ...change } : i))));
  }

  /** Forgets an instance and its tokens on this phone. */
  async remove(id: string): Promise<void> {
    await this.store.remove(tokensKey(id));
    const list = (await this.list()).filter((i) => i.id !== id);
    await this.store.set(LIST, JSON.stringify(list));
    if ((await this.store.get(ACTIVE)) === id) {
      if (list[0]) await this.setActive(list[0].id);
      else await this.store.remove(ACTIVE);
    }
  }

  async tokens(id: string): Promise<Tokens | null> {
    const t = parse<Partial<Tokens> | null>(await this.store.get(tokensKey(id)), null);
    return validTokens(t) ? t : null;
  }

  async saveTokens(id: string, tokens: Tokens): Promise<void> {
    await this.store.set(tokensKey(id), JSON.stringify(tokens));
  }

  async clearTokens(id: string): Promise<void> {
    await this.store.remove(tokensKey(id));
  }
}

/** An in-memory store, for tests. */
export function memoryStore(): KeyValueStore & { data: Map<string, string> } {
  const data = new Map<string, string>();
  return {
    data,
    get: async (k) => data.get(k) ?? null,
    set: async (k, v) => {
      data.set(k, v);
    },
    remove: async (k) => {
      data.delete(k);
    },
  };
}
