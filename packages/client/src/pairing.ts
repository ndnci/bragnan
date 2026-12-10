/**
 * Pairing this phone with an instance (ADR-0033, protocol of B-013): the signed discovery
 * document proves which instance answers, the one-time code becomes this phone's own session.
 * Nothing is sent to a server that cannot prove it holds the pinned key.
 */
import { ed25519 } from "@noble/curves/ed25519.js";
import { sha256 } from "@noble/hashes/sha2.js";
import {
  fingerprintOf,
  parsePairingLink,
  verifyDiscovery,
  type Discovery,
  type PairingCrypto,
  type PairingLink,
} from "@bragnan/sdk";
import type { Instance, Tokens } from "./instances";

/** SHA-256 and Ed25519 in plain JavaScript: React Native has no WebCrypto for them. */
export const nobleCrypto: PairingCrypto = {
  async sha256(data) {
    return sha256(data);
  },
  async verifyEd25519(publicKey, signature, message) {
    try {
      return ed25519.verify(signature, message, publicKey);
    } catch {
      return false;
    }
  },
};

export type PairingError =
  | "invalid_link"
  | "insecure_url"
  | "unreachable"
  | "not_bragnan"
  | "wrong_instance"
  | "code_refused"
  | "rate_limited";

export class PairingFailure extends Error {
  constructor(readonly reason: PairingError) {
    super(reason);
    this.name = "PairingFailure";
  }
}

/** HTTPS only; plain HTTP is accepted by development builds (a test instance on the desk). */
export function normalizeUrl(raw: string, allowHttp: boolean): string {
  let u: URL;
  try {
    u = new URL(raw.trim());
  } catch {
    throw new PairingFailure("invalid_link");
  }
  if (u.protocol !== "https:" && !(allowHttp && u.protocol === "http:")) {
    throw new PairingFailure("insecure_url");
  }
  if (u.username || u.password || u.search || u.hash) throw new PairingFailure("invalid_link");
  return `${u.origin}${u.pathname}`.replace(/\/+$/, "");
}

/** A link from the QR code, or what the person typed: the address, the code and, if shown, the key. */
export function readLink(text: string): PairingLink | null {
  return parsePairingLink(text.trim());
}

type Fetch = typeof fetch;

async function discovery(url: string, f: Fetch): Promise<{ document: string; signature: string }> {
  let r: Response;
  try {
    r = await f(`${url}/.well-known/bragnan`, { headers: { accept: "application/json" } });
  } catch {
    throw new PairingFailure("unreachable");
  }
  if (!r.ok) throw new PairingFailure("not_bragnan");
  const body = (await r.json().catch(() => null)) as { document?: unknown; signature?: unknown } | null;
  if (typeof body?.document !== "string" || typeof body.signature !== "string") {
    throw new PairingFailure("not_bragnan");
  }
  return { document: body.document, signature: body.signature };
}

/**
 * Reads who answers at `url`. With `pinned`, the document must be signed by that key. Without it
 * (an address and code typed by hand), the document must at least be signed by the key it names:
 * the person then compares the fingerprint with the one their instance shows.
 */
export async function inspect(
  url: string,
  f: Fetch,
  pinned?: string,
  c: PairingCrypto = nobleCrypto,
): Promise<Discovery> {
  const signed = await discovery(url, f);
  let claimed: string;
  try {
    claimed = (JSON.parse(signed.document) as Discovery).fingerprint;
  } catch {
    throw new PairingFailure("not_bragnan");
  }
  const doc = await verifyDiscovery(signed, pinned ?? claimed, c);
  if (!doc) throw new PairingFailure(pinned ? "wrong_instance" : "not_bragnan");
  return doc;
}

export interface Paired {
  instance: Instance;
  tokens: Tokens;
}

/**
 * Trades the one-time code for this phone's session, once the instance proved its key. The
 * answer must name the same instance and key.
 */
export async function redeem(
  url: string,
  code: string,
  doc: Discovery,
  deviceName: string,
  f: Fetch,
  now: Date = new Date(),
): Promise<Paired> {
  let r: Response;
  try {
    r = await f(`${url}/api/v1/auth/pair`, {
      method: "POST",
      headers: { "content-type": "application/json", accept: "application/json" },
      body: JSON.stringify({ code: code.trim(), device_name: deviceName.slice(0, 120) }),
    });
  } catch {
    throw new PairingFailure("unreachable");
  }
  if (r.status === 429) throw new PairingFailure("rate_limited");
  if (!r.ok) throw new PairingFailure("code_refused");
  const body = (await r.json()) as {
    kind?: string;
    token?: string;
    expires_at?: string;
    refresh_token?: string;
    fingerprint?: string;
    instance_id?: string;
  };
  if (body.fingerprint !== doc.fingerprint || body.instance_id !== doc.instance_id) {
    throw new PairingFailure("wrong_instance");
  }
  if (!body.token || !body.refresh_token || !body.expires_at) throw new PairingFailure("code_refused");
  return {
    instance: {
      id: doc.instance_id,
      url,
      fingerprint: doc.fingerprint,
      name: new URL(url).host,
      pairedAt: now.toISOString(),
    },
    tokens: { token: body.token, expiresAt: body.expires_at, refreshToken: body.refresh_token },
  };
}

/** The whole flow from a scanned or pasted `bragnan://pair` link. */
export async function pairFromLink(
  link: PairingLink,
  deviceName: string,
  f: Fetch,
  allowHttp: boolean,
  c: PairingCrypto = nobleCrypto,
): Promise<Paired> {
  const url = normalizeUrl(link.url, allowHttp);
  const doc = await inspect(url, f, link.fingerprint, c);
  return redeem(url, link.code, doc, deviceName, f);
}

export type MoveCheck =
  | { kind: "same" }
  /** The instance, proven by its pinned key, now announces another address. */
  | { kind: "moved"; url: string }
  /** Whoever answers does not hold the pinned key: do not send it anything. */
  | { kind: "untrusted" }
  | { kind: "unreachable" };

/**
 * Checks the paired instance's discovery document. A new address is only offered when the
 * document is signed by the pinned key and the new address proves the same key; the person
 * decides, nothing is followed silently.
 */
export async function checkAddress(
  instance: Instance,
  f: Fetch,
  allowHttp: boolean,
  c: PairingCrypto = nobleCrypto,
): Promise<MoveCheck> {
  let doc: Discovery;
  try {
    doc = await inspect(instance.url, f, instance.fingerprint, c);
  } catch (e) {
    if (e instanceof PairingFailure && e.reason === "unreachable") return { kind: "unreachable" };
    return { kind: "untrusted" };
  }
  let announced: string;
  try {
    announced = normalizeUrl(doc.url, allowHttp);
  } catch {
    return { kind: "same" };
  }
  if (announced === instance.url) return { kind: "same" };
  try {
    await inspect(announced, f, instance.fingerprint, c);
  } catch {
    return { kind: "same" };
  }
  return { kind: "moved", url: announced };
}

export { fingerprintOf };
