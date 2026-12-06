import { describe, expect, it } from "vitest";
import { fingerprintOf, parsePairingLink, verifyDiscovery } from "./pairing";

const b64url = (b: Uint8Array) =>
  btoa(String.fromCharCode(...b))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");

async function signedDoc(url = "https://bragnan.example.test") {
  const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, [
    "sign",
    "verify",
  ])) as CryptoKeyPair;
  const raw = new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey));
  const fingerprint = await fingerprintOf(raw);
  const document = JSON.stringify({
    protocol: "bragnan/1",
    instance_id: "0190f0aa-0000-7000-8000-000000000001",
    url,
    api: `${url}/api/v1`,
    public_key: b64url(raw),
    fingerprint,
    issued_at: "2026-12-06T10:00:00Z",
  });
  const signature = b64url(
    new Uint8Array(
      await crypto.subtle.sign({ name: "Ed25519" }, pair.privateKey, new TextEncoder().encode(document)),
    ),
  );
  return { document, signature, fingerprint };
}

describe("pairing", () => {
  it("parses pairing links and refuses odd ones", () => {
    expect(
      parsePairingLink("bragnan://pair?url=https%3A%2F%2Fai.example.test%2F&code=bgp_abc&fp=SHA256%3Axyz"),
    ).toEqual({ url: "https://ai.example.test", code: "bgp_abc", fingerprint: "SHA256:xyz" });
    expect(parsePairingLink("bragnan://pair?url=javascript%3Aalert(1)&code=bgp_a&fp=SHA256%3Ax")).toBeNull();
    expect(parsePairingLink("https://ai.example.test/?code=bgp_a")).toBeNull();
    expect(parsePairingLink("bragnan://pair?url=https%3A%2F%2Fa.test&code=nope&fp=SHA256%3Ax")).toBeNull();
  });

  it("accepts a document signed by the pinned key only", async () => {
    const good = await signedDoc();
    expect((await verifyDiscovery(good, good.fingerprint))?.api).toBe("https://bragnan.example.test/api/v1");
    // Another key, even with a valid signature of its own, is not the paired instance.
    const other = await signedDoc();
    expect(await verifyDiscovery(other, good.fingerprint)).toBeNull();
    // A changed document breaks the signature.
    const forged = { ...good, document: good.document.replace("bragnan.example", "evil.example") };
    expect(await verifyDiscovery(forged, good.fingerprint)).toBeNull();
  });
});
