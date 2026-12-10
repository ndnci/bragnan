import { describe, expect, it } from "vitest";
import { Instances, memoryStore } from "./instances";
import { Session, SignedOut } from "./session";

const url = "https://ai.example.test";
const instance = { id: "i1", url, fingerprint: "SHA256:x", name: "ai.example.test", pairedAt: "" };
const now = Date.parse("2026-12-10T10:00:00Z");

async function setup(expiresAt: string) {
  const store = memoryStore();
  const instances = new Instances(store);
  await instances.add(instance, { token: "a1", refreshToken: "r1", expiresAt });
  return { store, instances };
}

describe("instances", () => {
  it("keeps several instances, the active one and their tokens", async () => {
    const instances = new Instances(memoryStore());
    expect(await instances.active()).toBeUndefined();
    await instances.add(instance, { token: "a", refreshToken: "r", expiresAt: "z" });
    await instances.add(
      { ...instance, id: "i2", name: "two" },
      { token: "b", refreshToken: "s", expiresAt: "z" },
    );
    expect((await instances.active())?.id).toBe("i2");
    await instances.setActive("i1");
    expect((await instances.active())?.id).toBe("i1");
    await instances.remove("i1");
    expect((await instances.active())?.id).toBe("i2");
    expect(await instances.tokens("i1")).toBeNull();
    expect((await instances.tokens("i2"))?.token).toBe("b");
  });
});

describe("session", () => {
  it("adds the token, and refreshes once for concurrent requests, saving the new pair first", async () => {
    const { instances } = await setup("2026-12-10T10:00:30Z"); // expires in 30 s: refresh first
    let refreshes = 0;
    const seen: string[] = [];
    const f = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const req = new Request(input, init);
      if (req.url.endsWith("/api/v1/auth/refresh")) {
        refreshes++;
        expect(JSON.parse(await req.text())).toEqual({ refresh_token: "r1" });
        await new Promise((r) => setTimeout(r, 5));
        return Response.json({
          status: "ok",
          token: "a2",
          refresh_token: "r2",
          expires_at: "2026-12-10T11:00:00Z",
        });
      }
      seen.push(req.headers.get("authorization") ?? "");
      return Response.json({ ok: true });
    }) as typeof fetch;
    const s = new Session(
      instance,
      instances,
      f,
      () => undefined,
      () => now,
    );
    await Promise.all([s.fetch(`${url}/api/v1/me`), s.fetch(`${url}/api/v1/tasks`), s.fetch(`${url}/x`)]);
    expect(refreshes).toBe(1);
    expect(seen).toEqual(["Bearer a2", "Bearer a2", "Bearer a2"]);
    expect(await instances.tokens("i1")).toEqual({
      token: "a2",
      refreshToken: "r2",
      expiresAt: "2026-12-10T11:00:00Z",
    });
  });

  it("retries once after a 401 with a fresh token, and keeps the request body", async () => {
    const { instances } = await setup("2026-12-10T12:00:00Z");
    const bodies: string[] = [];
    const f = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const req = new Request(input, init);
      if (req.url.endsWith("/auth/refresh")) {
        return Response.json({ token: "a2", refresh_token: "r2", expires_at: "2026-12-10T13:00:00Z" });
      }
      bodies.push(await req.text());
      return req.headers.get("authorization") === "Bearer a1"
        ? new Response(null, { status: 401 })
        : Response.json({ ok: true });
    }) as typeof fetch;
    const s = new Session(
      instance,
      instances,
      f,
      () => undefined,
      () => now,
    );
    const r = await s.fetch(new Request(`${url}/api/v1/runs`, { method: "POST", body: '{"text":"hi"}' }));
    expect(r.status).toBe(200);
    expect(bodies).toEqual(['{"text":"hi"}', '{"text":"hi"}']);
  });

  it("signs out on this phone when the instance refuses the refresh token", async () => {
    const { instances } = await setup("2026-12-10T10:00:10Z");
    let signedOut = 0;
    const f = (async () => new Response(null, { status: 401 })) as typeof fetch;
    const s = new Session(
      instance,
      instances,
      f,
      () => signedOut++,
      () => now,
    );
    await expect(s.fetch(`${url}/api/v1/me`)).rejects.toBeInstanceOf(SignedOut);
    expect(signedOut).toBe(1);
    expect(await instances.tokens("i1")).toBeNull();
    await expect(s.fetch(`${url}/api/v1/me`)).rejects.toBeInstanceOf(SignedOut);
    expect(signedOut).toBe(1);
  });

  it("keeps the tokens when the phone is offline", async () => {
    const { instances } = await setup("2026-12-10T10:00:10Z");
    const f = (async () => {
      throw new TypeError("offline");
    }) as typeof fetch;
    const s = new Session(
      instance,
      instances,
      f,
      () => undefined,
      () => now,
    );
    await expect(s.fetch(`${url}/api/v1/me`)).rejects.toThrow();
    expect((await instances.tokens("i1"))?.refreshToken).toBe("r1");
  });
});
