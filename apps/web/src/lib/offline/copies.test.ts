import { beforeEach, describe, expect, it, vi } from "vitest";
import { Copies, KEPT_AT, KEPT_DAYS } from "./copies";
import type { Copy, Store } from "./store";

class Memory implements Store {
  all = new Map<string, Copy>();
  get = async (key: string) => this.all.get(key);
  put = async (copy: Copy) => void this.all.set(copy.key, copy);
  trim = async () => undefined;
  clear = async () => this.all.clear();
}

const ID = "01a2bf05-0000-7000-8000-000000000000";
const read = (path: string, init?: RequestInit) => new Request(`http://local/api/v1/${path}`, init);
const json = (body: unknown, status = 200) => Response.json(body, { status });
/** Copies are written after the answer is given. */
const written = () => new Promise((resolve) => setTimeout(resolve, 5));

let store: Memory;
let on: boolean;
let now: number;
const ask = vi.fn<(request: Request) => Promise<Response>>();
const tell = vi.fn<(at: number | "missing" | null) => void>();
let copies: Copies;

beforeEach(() => {
  store = new Memory();
  on = true;
  now = 1_000;
  ask.mockReset();
  tell.mockReset();
  copies = new Copies(
    store,
    ask,
    () => on,
    tell,
    () => now,
  );
});

describe("the copies of a device", () => {
  it("says that something is not here, when nobody answers and nothing was kept", async () => {
    ask.mockRejectedValue(new TypeError("Failed to fetch"));
    await expect(copies.fetch(read("tasks"))).rejects.toThrow("Failed to fetch");
    expect(tell).toHaveBeenLastCalledWith("missing");
    // What is never kept says nothing: its screen does.
    tell.mockReset();
    await expect(copies.fetch(read("vault/secrets"))).rejects.toThrow("Failed to fetch");
    expect(tell).not.toHaveBeenCalled();
  });

  it("gives what was read last when nobody answers, and says since when", async () => {
    ask.mockResolvedValueOnce(json([{ title: "Buy bread" }]));
    await copies.fetch(read("tasks?done=false"));
    await written();
    now = 5_000;
    ask.mockRejectedValueOnce(new TypeError("Failed to fetch"));
    const kept = await copies.fetch(read("tasks?done=false"));
    expect(await kept.json()).toEqual([{ title: "Buy bread" }]);
    expect(kept.headers.get(KEPT_AT)).toBe("1000");
    expect(tell).toHaveBeenLastCalledWith(1_000);
  });

  it("gives it too when a proxy answers in place of the server", async () => {
    ask.mockResolvedValueOnce(json({ unread: 2 })).mockResolvedValueOnce(json({}, 502));
    await copies.fetch(read("notifications/count"));
    await written();
    expect(await (await copies.fetch(read("notifications/count"))).json()).toEqual({ unread: 2 });
  });

  it("does not hide a refusal of the server behind a copy", async () => {
    ask.mockResolvedValueOnce(json([])).mockResolvedValueOnce(json({ code: "forbidden" }, 403));
    await copies.fetch(read("tasks"));
    await written();
    expect((await copies.fetch(read("tasks"))).status).toBe(403);
  });

  it("fails as before when nothing was kept", async () => {
    ask.mockRejectedValueOnce(new TypeError("Failed to fetch"));
    await expect(copies.fetch(read("tasks"))).rejects.toThrow("Failed to fetch");
  });

  it("writes neither what is not in the list, nor a private request, nor a change", async () => {
    ask.mockImplementation(async (r) => json({ id: ID, private: r.url.endsWith(ID) ? "blank" : null }));
    await copies.fetch(read("vault/items"));
    await copies.fetch(read(`runs/${ID}`));
    await copies.fetch(read("tasks", { method: "POST" }));
    await written();
    expect(store.all.size).toBe(0);
  });

  it("keeps the answer of a request only once it knows that the request is not private", async () => {
    ask.mockImplementation(async (r) => json(r.url.endsWith("answer") ? { markdown: "Yes." } : { id: ID }));
    await copies.fetch(read(`runs/${ID}/answer`));
    await written();
    expect(store.all.size).toBe(0);
    await copies.fetch(read(`runs/${ID}`));
    await written();
    await copies.fetch(read(`runs/${ID}/answer`));
    await written();
    expect(store.all.size).toBe(2);
  });

  it("writes nothing on a device that does not keep copies, and shows none", async () => {
    await store.put({ key: "/api/v1/tasks", at: now, body: [] });
    on = false;
    ask.mockResolvedValueOnce(json([])).mockRejectedValueOnce(new TypeError("Failed to fetch"));
    await copies.fetch(read("goals"));
    await written();
    expect(store.all.size).toBe(1);
    await expect(copies.fetch(read("tasks"))).rejects.toThrow();
  });

  it("forgets everything once signed out, or when somebody else signs in", async () => {
    ask.mockResolvedValueOnce(json({ user: { id: "ada" } })).mockResolvedValueOnce(json([1]));
    await copies.fetch(read("me"));
    await written();
    await copies.fetch(read("tasks"));
    await written();
    expect(store.all.size).toBe(2);
    ask.mockResolvedValueOnce(json({ user: { id: "sam" } }));
    await copies.fetch(read("me"));
    await written();
    expect([...store.all.keys()]).toEqual(["/api/v1/me"]);
    ask.mockResolvedValueOnce(json({ code: "unauthenticated" }, 401));
    await copies.fetch(read("me"));
    expect(store.all.size).toBe(0);
  });

  it("shows no copy past its days", async () => {
    await store.put({ key: "/api/v1/tasks", at: 0, body: [] });
    now = KEPT_DAYS * 86_400_000 + 1;
    expect(await copies.read("/api/v1/tasks")).toBeUndefined();
  });
});
