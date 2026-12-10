/**
 * Device side of pairing (B-013): read a `bragnan://pair` link, check the instance's signed
 * discovery document against the fingerprint from the link, then redeem the one-time code.
 *
 * Uses WebCrypto Ed25519 and SHA-256 by default (browsers, extensions, Node 20+). Runtimes without
 * them (React Native) pass their own `PairingCrypto`.
 */

/** The two primitives pairing needs. */
export interface PairingCrypto {
  sha256(data: Uint8Array<ArrayBuffer>): Promise<Uint8Array>;
  verifyEd25519(
    publicKey: Uint8Array<ArrayBuffer>,
    signature: Uint8Array<ArrayBuffer>,
    message: Uint8Array<ArrayBuffer>,
  ): Promise<boolean>;
}

/** WebCrypto's SHA-256 and Ed25519. */
export const webCrypto: PairingCrypto = {
  async sha256(data) {
    return new Uint8Array(await crypto.subtle.digest("SHA-256", data));
  },
  async verifyEd25519(publicKey, signature, message) {
    const key = await crypto.subtle.importKey("raw", publicKey, { name: "Ed25519" }, false, ["verify"]);
    return crypto.subtle.verify({ name: "Ed25519" }, key, signature, message);
  },
};

export interface PairingLink {
  /** Public URL of the instance. */
  url: string;
  /** One-time code (`bgp_…`). */
  code: string;
  /** `SHA256:…` fingerprint of the instance key, to pin. */
  fingerprint: string;
}

/** Parses `bragnan://pair?url=…&code=…&fp=…`; only http(s) instance URLs are accepted. */
export function parsePairingLink(link: string): PairingLink | null {
  const prefix = "bragnan://pair?";
  if (!link.startsWith(prefix)) return null;
  const q = new URLSearchParams(link.slice(prefix.length));
  const url = q.get("url");
  const code = q.get("code");
  const fingerprint = q.get("fp");
  if (!url || !code?.startsWith("bgp_") || !fingerprint?.startsWith("SHA256:")) return null;
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return null;
  }
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") return null;
  return { url: url.replace(/\/+$/, ""), code, fingerprint };
}

export interface Discovery {
  protocol: string;
  instance_id: string;
  url: string;
  api: string;
  public_key: string;
  fingerprint: string;
  issued_at: string;
}

function fromBase64Url(s: string): Uint8Array<ArrayBuffer> {
  const b64 = s.replace(/-/g, "+").replace(/_/g, "/") + "===".slice((s.length + 3) % 4);
  const bin = atob(b64);
  const out = new Uint8Array(new ArrayBuffer(bin.length));
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function toBase64Url(bytes: Uint8Array): string {
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** `SHA256:` + Base64url of the SHA-256 of an Ed25519 public key. */
export async function fingerprintOf(
  publicKey: Uint8Array<ArrayBuffer>,
  c: PairingCrypto = webCrypto,
): Promise<string> {
  return `SHA256:${toBase64Url(await c.sha256(publicKey))}`;
}

/**
 * Verifies a discovery document (`GET /.well-known/bragnan`) against the pinned fingerprint.
 * Returns the document, or `null` when the server cannot prove it is the paired instance: never
 * follow a URL or send a code in that case.
 */
export async function verifyDiscovery(
  signed: { document: string; signature: string },
  pinnedFingerprint: string,
  c: PairingCrypto = webCrypto,
): Promise<Discovery | null> {
  let doc: Discovery;
  try {
    doc = JSON.parse(signed.document) as Discovery;
  } catch {
    return null;
  }
  if (doc.protocol !== "bragnan/1" || doc.fingerprint !== pinnedFingerprint) return null;
  try {
    const publicKey = fromBase64Url(doc.public_key);
    if ((await fingerprintOf(publicKey, c)) !== pinnedFingerprint) return null;
    const ok = await c.verifyEd25519(
      publicKey,
      fromBase64Url(signed.signature),
      new TextEncoder().encode(signed.document),
    );
    return ok ? doc : null;
  } catch {
    return null;
  }
}
