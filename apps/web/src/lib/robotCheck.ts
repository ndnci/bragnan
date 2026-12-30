/**
 * The check against robots of the sign-in (ADR-0278). Bragnan's own is a calculation: find a number such that the
 * SHA-256 of the puzzle followed by it begins with enough zero bits. Nobody outside hears of it. It is made here, in
 * slices, because the hash of the browser answers one question at a time, far too slowly for a quarter of a million.
 */

const K = new Uint32Array(64);
const START = new Uint32Array(8);
{
  // The first bits of the cube and square roots of the first prime numbers, as the standard says.
  const bits = (x: number) => ((x - Math.floor(x)) * 2 ** 32) | 0;
  for (let n = 2, i = 0; i < 64; n++) {
    let prime = true;
    for (let d = 2; d * d <= n; d++) if (n % d === 0) prime = false;
    if (!prime) continue;
    if (i < 8) START[i] = bits(Math.sqrt(n));
    K[i++] = bits(Math.cbrt(n));
  }
}

const W = new Uint32Array(64);

/** Mixes one block of 64 bytes, already in `W[0..16]`, into `h`. */
function mix(h: Uint32Array) {
  for (let i = 16; i < 64; i++) {
    const a = W[i - 15]!;
    const b = W[i - 2]!;
    const s0 = ((a >>> 7) | (a << 25)) ^ ((a >>> 18) | (a << 14)) ^ (a >>> 3);
    const s1 = ((b >>> 17) | (b << 15)) ^ ((b >>> 19) | (b << 13)) ^ (b >>> 10);
    W[i] = (W[i - 16]! + s0 + W[i - 7]! + s1) | 0;
  }
  let [a, b, c, d, e, f, g, x] = h as unknown as [
    number,
    number,
    number,
    number,
    number,
    number,
    number,
    number,
  ];
  for (let i = 0; i < 64; i++) {
    const s1 = ((e >>> 6) | (e << 26)) ^ ((e >>> 11) | (e << 21)) ^ ((e >>> 25) | (e << 7));
    const t1 = (x + s1 + ((e & f) ^ (~e & g)) + K[i]! + W[i]!) | 0;
    const s0 = ((a >>> 2) | (a << 30)) ^ ((a >>> 13) | (a << 19)) ^ ((a >>> 22) | (a << 10));
    const t2 = (s0 + ((a & b) ^ (a & c) ^ (b & c))) | 0;
    x = g;
    g = f;
    f = e;
    e = (d + t1) | 0;
    d = c;
    c = b;
    b = a;
    a = (t1 + t2) | 0;
  }
  h[0]! += a;
  h[1]! += b;
  h[2]! += c;
  h[3]! += d;
  h[4]! += e;
  h[5]! += f;
  h[6]! += g;
  h[7]! += x;
}

function load(bytes: Uint8Array, at: number) {
  for (let i = 0; i < 16; i++) {
    const j = at + i * 4;
    W[i] = (bytes[j]! << 24) | (bytes[j + 1]! << 16) | (bytes[j + 2]! << 8) | bytes[j + 3]!;
  }
}

/** Hashes texts that begin the same: the blocks they share are mixed once. */
export function hasher(start: string) {
  const encoder = new TextEncoder();
  const first = encoder.encode(start);
  const shared = first.length - (first.length % 64);
  const state = START.slice();
  for (let at = 0; at < shared; at += 64) {
    load(first, at);
    mix(state);
  }
  const rest = first.subarray(shared);
  const h = new Uint32Array(8);
  /** The hash of `start` followed by `end`, valid until the next call. */
  return (end: string): Uint32Array => {
    const tail = encoder.encode(end);
    const length = rest.length + tail.length;
    const block = new Uint8Array((((length + 8) >> 6) + 1) * 64);
    block.set(rest);
    block.set(tail, rest.length);
    block[length] = 0x80;
    new DataView(block.buffer).setUint32(block.length - 4, (shared + length) * 8);
    h.set(state);
    for (let at = 0; at < block.length; at += 64) {
      load(block, at);
      mix(h);
    }
    return h;
  };
}

function zeros(h: Uint32Array): number {
  let n = 0;
  for (const word of h) {
    n += Math.clz32(word);
    if (word !== 0) break;
  }
  return n;
}

/** How long it works before it lets the page breathe. */
const SLICE_MS = 12;

/** Solves a puzzle of the server (`expires.bits.random.signature`); null once `signal` says to stop. */
export async function solve(puzzle: string, signal?: AbortSignal): Promise<string | null> {
  const bits = Number(puzzle.split(".")[1]);
  const hash = hasher(`${puzzle}.`);
  for (let n = 0; ; ) {
    if (signal?.aborted) return null;
    const until = performance.now() + SLICE_MS;
    do {
      for (const end = n + 256; n < end; n++) if (zeros(hash(String(n))) >= bits) return `${puzzle}.${n}`;
    } while (performance.now() < until);
    await new Promise((r) => setTimeout(r, 0));
  }
}

/** The outside services, each shown in a frame of its own ([`/robot-check`]). */
export const OUTSIDE_CHECKS = ["turnstile", "hcaptcha", "recaptcha", "friendly_captcha"] as const;
export type OutsideCheckId = (typeof OUTSIDE_CHECKS)[number];
export const isOutside = (id: string | null | undefined): id is OutsideCheckId =>
  (OUTSIDE_CHECKS as readonly (string | null | undefined)[]).includes(id);

/** What the frame tells the page. */
export type CheckSaid =
  | { bragnanCheck: "answer"; answer: string }
  | { bragnanCheck: "gone" | "failed" }
  | { bragnanCheck: "size"; height: number };

export const isCheckSaid = (data: unknown): data is CheckSaid =>
  typeof data === "object" && data !== null && "bragnanCheck" in data;
