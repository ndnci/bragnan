import { describe, expect, it } from "vitest";
import { creationOptions, fromBase64url, requestOptions, toBase64url } from "./passkeys";

describe("passkeys", () => {
  it("round-trips base64url", () => {
    const bytes = new Uint8Array([0, 1, 250, 251, 252, 253, 254, 255]);
    const text = toBase64url(bytes);
    expect(text).not.toMatch(/[+/=]/);
    expect([...fromBase64url(text)]).toEqual([...bytes]);
    expect(toBase64url(new Uint8Array())).toBe("");
  });

  it("decodes the binary fields of ceremony options", () => {
    const created = creationOptions({
      challenge: "AAEC",
      rp: { id: "localhost", name: "Bragnan" },
      user: { id: "AwQF", name: "ada@example.test", displayName: "Ada" },
      pubKeyCredParams: [{ type: "public-key", alg: -7 }],
      excludeCredentials: [{ type: "public-key", id: "Bgc", transports: ["internal"] }],
    });
    expect([...new Uint8Array(created.challenge as ArrayBuffer)]).toEqual([0, 1, 2]);
    expect([...new Uint8Array(created.user.id as ArrayBuffer)]).toEqual([3, 4, 5]);
    expect(created.excludeCredentials?.[0]?.transports).toEqual(["internal"]);
    const requested = requestOptions({ challenge: "AAEC", rpId: "localhost" });
    expect(requested.rpId).toBe("localhost");
    expect(requested.allowCredentials).toEqual([]);
  });
});
