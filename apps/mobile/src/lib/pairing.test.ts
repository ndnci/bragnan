import { describe, expect, it } from "vitest";
import { ed25519 } from "@noble/curves/ed25519.js";
import { checkAddress, inspect, normalizeUrl, pairFromLink, PairingFailure, readLink } from "./pairing";
import { fingerprintOf } from "@bragnan/sdk";
import { nobleCrypto } from "./pairing";

const b64url = (b: Uint8Array) =>
  btoa(String.fromCharCode(...b))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");

/** A fake instance: its key, its signed discovery document, and a pairing endpoint. */
async function instance(url: string, announce = url) {
  const secret = ed25519.utils.randomSecretKey();
  const pub = new Uint8Array(ed25519.getPublicKey(secret));
  const fingerprint = await fingerprintOf(pub, nobleCrypto);
  const id = crypto.randomUUID();
  const doc = (u: string) =>
    JSON.stringify({
      protocol: "bragnan/1",
      instance_id: id,
      url: u,
      api: `${u}/api/v1`,
      public_key: b64url(pub),
      fingerprint,
      issued_at: "2026-12-10T10:00:00Z",
    });
  const signed = (u: string) => {
    const document = doc(u);
    return { document, signature: b64url(ed25519.sign(new TextEncoder().encode(document), secret)) };
  };
  return { id, fingerprint, signed, announce };
}

type Route = (req: { url: string; init?: RequestInit }) => Response | Promise<Response>;

function fakeFetch(routes: Record<string, Route>): typeof fetch {
  return (async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    const route = routes[url];
    if (!route) throw new TypeError("network");
    return route({ url, init });
  }) as typeof fetch;
}

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

describe("pairing", () => {
  it("accepts HTTPS addresses only, unless a development build allows HTTP", () => {
    expect(normalizeUrl("https://ai.example.test/", false)).toBe("https://ai.example.test");
    expect(normalizeUrl("https://ai.example.test/bragnan/", false)).toBe("https://ai.example.test/bragnan");
    expect(() => normalizeUrl("http://ai.example.test", false)).toThrow(PairingFailure);
    expect(normalizeUrl("http://192.168.1.10:8080", true)).toBe("http://192.168.1.10:8080");
    expect(() => normalizeUrl("https://u:p@ai.example.test", false)).toThrow(PairingFailure);
    expect(readLink("hello")).toBeNull();
  });

  it("pairs from a link once the instance proves the pinned key, and only then sends the code", async () => {
    const url = "https://ai.example.test";
    const inst = await instance(url);
    const sent: string[] = [];
    const f = fakeFetch({
      [`${url}/.well-known/bragnan`]: () => json(inst.signed(url)),
      [`${url}/api/v1/auth/pair`]: ({ init }) => {
        sent.push(String(init?.body));
        return json({
          kind: "mobile",
          token: "tok",
          expires_at: "2026-12-10T11:00:00Z",
          refresh_token: "ref",
          fingerprint: inst.fingerprint,
          instance_id: inst.id,
        });
      },
    });
    const link = readLink(
      `bragnan://pair?url=${encodeURIComponent(url)}&code=bgp_abc&fp=${encodeURIComponent(inst.fingerprint)}`,
    );
    const paired = await pairFromLink(link!, "Ada's phone", f, false);
    expect(paired.instance).toMatchObject({
      id: inst.id,
      url,
      fingerprint: inst.fingerprint,
      name: "ai.example.test",
    });
    expect(paired.tokens).toEqual({ token: "tok", refreshToken: "ref", expiresAt: "2026-12-10T11:00:00Z" });
    expect(JSON.parse(sent[0]!)).toEqual({ code: "bgp_abc", device_name: "Ada's phone" });

    // Another server at that address, with its own valid key: the code is never sent.
    const impostor = await instance(url);
    sent.length = 0;
    const g = fakeFetch({
      [`${url}/.well-known/bragnan`]: () => json(impostor.signed(url)),
      [`${url}/api/v1/auth/pair`]: () => {
        sent.push("code");
        return json({});
      },
    });
    await expect(pairFromLink(link!, "x", g, false)).rejects.toMatchObject({ reason: "wrong_instance" });
    expect(sent).toEqual([]);
  });

  it("checks a document typed by hand against the key it names", async () => {
    const url = "https://ai.example.test";
    const inst = await instance(url);
    const good = fakeFetch({ [`${url}/.well-known/bragnan`]: () => json(inst.signed(url)) });
    expect((await inspect(url, good)).fingerprint).toBe(inst.fingerprint);
    const tampered = fakeFetch({
      [`${url}/.well-known/bragnan`]: () => {
        const s = inst.signed(url);
        return json({ ...s, document: s.document.replace("bragnan/1", "bragnan/1 ") });
      },
    });
    await expect(inspect(url, tampered)).rejects.toMatchObject({ reason: "not_bragnan" });
  });

  it("offers a new address only when both addresses prove the pinned key", async () => {
    const old = "https://old.example.test";
    const next = "https://new.example.test";
    const inst = await instance(old);
    const paired = { id: inst.id, url: old, fingerprint: inst.fingerprint, name: "old", pairedAt: "" };
    const moved = fakeFetch({
      [`${old}/.well-known/bragnan`]: () => json(inst.signed(next)),
      [`${next}/.well-known/bragnan`]: () => json(inst.signed(next)),
    });
    expect(await checkAddress(paired, moved, false)).toEqual({ kind: "moved", url: next });
    // The new address does not answer as the instance: stay.
    const half = fakeFetch({ [`${old}/.well-known/bragnan`]: () => json(inst.signed(next)) });
    expect(await checkAddress(paired, half, false)).toEqual({ kind: "same" });
    // Someone else answers at the old address.
    const other = await instance(old);
    const taken = fakeFetch({ [`${old}/.well-known/bragnan`]: () => json(other.signed(old)) });
    expect(await checkAddress(paired, taken, false)).toEqual({ kind: "untrusted" });
    expect(await checkAddress(paired, fakeFetch({}), false)).toEqual({ kind: "unreachable" });
  });
});
