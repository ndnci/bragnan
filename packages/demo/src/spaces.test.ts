import { describe, expect, it } from "vitest";
import openapi from "@bragnan/sdk/openapi.json";
import { DemoApi } from "./api";
import { Contract, type ApiDocument } from "./contract";

const document: ApiDocument = openapi;
const contract = new Contract(document);
const START = Date.parse("2026-04-20T10:00:00Z");

interface Thread {
  id: string;
  title: string;
  unread: boolean;
  told: boolean;
  people: string[];
}
interface Page {
  thread: Thread;
  said: { who: string; mine: boolean; asked: string; status: string; answer: string | null }[];
}

function demo() {
  const clock = { now: START };
  const me = {
    ...(contract.blank(contract.schema("MeDto")) as object),
    user: { id: "0198c0de-0000-7000-8000-000000000001", display_name: "Alex Demo", locale: "en" },
    features: [],
    workspaces: [
      { id: "w1", kind: "personal", name: "Personal", role: "owner", default_name: true, icon: {} },
    ],
  };
  const responses = {
    "GET /api/v1/me": { status: 200, type: "application/json", body: JSON.stringify(me) },
  };
  const options = {
    contract: document,
    unknownReply: () => "This is a demo.",
    get now() {
      return clock.now;
    },
    cards: true,
  };
  return { api: new DemoApi({ responses }, [], "2026-04-20T10:00:00Z", options), clock };
}

async function said<T>(api: DemoApi, method: string, path: string, body?: unknown): Promise<T> {
  const url = new URL(`http://demo.test/api/v1${path}`);
  const response = api.handle(method, url, body === undefined ? null : JSON.stringify(body));
  expect(response.ok, `${method} ${path}: ${response.status}`).toBe(true);
  const answer = (await response.json()) as T;
  const promised = contract.find(method, url.pathname)?.answer;
  expect(promised && contract.problem(promised, answer), `${method} ${path}`).toBeNull();
  return answer;
}

/** The shared space of the account. */
async function house(api: DemoApi) {
  const me = await said<{ workspaces: { id: string; kind: string }[] }>(api, "GET", "/me");
  return me.workspaces.find((w) => w.kind !== "personal")!.id;
}

describe("the shared space of the demo", () => {
  it("has what several people asked, the last conversation first", async () => {
    const { api } = demo();
    const threads = await said<Thread[]>(api, "GET", `/workspaces/${await house(api)}/threads`);
    expect(threads.map((t) => t.title)).toEqual(["The roof", "The garden in August", "The menu of the week"]);
    expect(threads[0]).toMatchObject({ unread: true, people: ["Nora Lind", "Alex", "Elias Berg"] });
    const page = await said<Page>(api, "GET", `/threads/${threads[0]!.id}`);
    expect(page.said.map((s) => [s.who, s.mine])).toEqual([
      ["Nora Lind", false],
      ["Alex", true],
      ["Elias Berg", false],
    ]);
  });

  it("has no document to look into yet", async () => {
    const { api } = demo();
    const base = await said<object>(api, "GET", `/workspaces/${await house(api)}/knowledge`);
    expect(base).toEqual({ access: "manage", documents: [] });
  });

  it("answers a visitor there, and not in the cards of their own requests", async () => {
    const { api, clock } = demo();
    const space = await house(api);
    const before = api.said();
    const { run } = await said<{ run: { thread_id: string } }>(api, "POST", "/runs", {
      text: "Who has the keys?",
      workspace_id: space,
      shared: true,
    });
    expect(api.said()).not.toBe(before);
    expect(api.cards()).toEqual([]);
    const at = `/threads/${run.thread_id}`;
    expect((await said<Page>(api, "GET", at)).said).toMatchObject([
      { mine: true, asked: "Who has the keys?", status: "running", answer: null },
    ]);
    clock.now += 5_000;
    const { thread, said: lines } = await said<Page>(api, "GET", at);
    expect(thread.title).toBe("Who has the keys?");
    expect(lines).toMatchObject([{ status: "succeeded", answer: "This is a demo." }]);
  });

  it("is named, followed and deleted", async () => {
    const { api } = demo();
    const list = `/workspaces/${await house(api)}/threads`;
    const [roof] = await said<Thread[]>(api, "GET", list);
    const at = `/threads/${roof!.id}`;
    expect(await said<Thread>(api, "PUT", `${at}/mark`, { seen: true, told: false })).toMatchObject({
      unread: false,
      told: false,
    });
    expect((await said<Thread>(api, "PATCH", at, { title: "Our roof" })).title).toBe("Our roof");
    const refused = api.handle("PATCH", new URL(`http://demo.test/api/v1${at}`), '{"title":" "}');
    expect(refused.status).toBe(422);
    expect(api.handle("DELETE", new URL(`http://demo.test/api/v1${at}`), null).status).toBe(204);
    expect(await said<Thread[]>(api, "GET", list)).toHaveLength(2);
  });

  it("finds the spaces of the person by their name", async () => {
    const { api } = demo();
    const names = async (query: string) =>
      (await said<{ name: string }[]>(api, "GET", `/workspaces${query}`)).map((w) => w.name);
    const all = await names("");
    expect(all.length).toBeGreaterThan(1);
    expect(await names("?q=" + encodeURIComponent(all[1]!.toUpperCase()))).toEqual([all[1]]);
    expect(await names("?q=nothing-like-it")).toEqual([]);
  });

  it("says who is in it", async () => {
    const { api } = demo();
    const who = await said<{ role: string }[]>(api, "GET", `/workspaces/${await house(api)}/members`);
    expect(who.map((m) => m.role)).toEqual(["owner", "admin", "member"]);
    for (const set of ["guidance", "model-choice"])
      await said(api, "GET", `/workspaces/${await house(api)}/${set}`);
  });

  it("has automations, which who runs the space pauses", async () => {
    const { api } = demo();
    const at = `/workspaces/${await house(api)}/automations`;
    const all = () => said<{ id: string; name: string; mine: boolean; status: string }[]>(api, "GET", at);
    const [menu, bins] = await all();
    expect([menu, bins]).toMatchObject([
      { name: "The menu of the week", mine: true },
      { name: "Bins to take out", mine: false, status: "active" },
    ]);
    const before = api.said();
    expect(api.handle("POST", new URL(`http://demo.test/api/v1${at}/${bins!.id}/pause`), null).status).toBe(
      204,
    );
    expect(api.said()).not.toBe(before);
    expect((await all())[1]!.status).toBe("paused");
    // For oneself alone, and the same in its conversation.
    const told = new URL(`http://demo.test/api/v1${at}/${menu!.id}/told`);
    expect(api.handle("PUT", told, '{"told":false}').status).toBe(204);
    expect((await all())[0]).toMatchObject({ told: false, in_brief: "apart", status: "active" });
    // Who wants it in their brief wants to hear of it.
    const brief = new URL(`http://demo.test/api/v1${at}/${menu!.id}/in-brief`);
    expect(api.handle("PUT", brief, '{"in_brief":true}').status).toBe(204);
    expect((await all())[0]).toMatchObject({ told: true, in_brief: "told" });
  });

  it("finds somebody by name, invites them once, and takes the invitation back", async () => {
    const { api } = demo();
    const { workspaces } = await said<{ workspaces: { id: string; kind: string }[] }>(api, "GET", "/me");
    const at = `/workspaces/${workspaces.find((w) => w.kind === "family")!.id}`;
    const find = (q = "") =>
      said<{ id: string; display_name: string; invited: boolean }[]>(api, "GET", `${at}/findable?q=${q}`);
    expect((await find()).length).toBeGreaterThan(3);
    const [grace] = await find("grace");
    expect(grace).toMatchObject({ display_name: "Grace Martin", invited: false });
    const made = await said<{ id: string; invitee_name: string }>(api, "POST", `${at}/invitations`, {
      user_id: grace!.id,
      role: "viewer",
    });
    expect(made).toMatchObject({ invitee_name: "Grace Martin", role: "viewer" });
    expect((await find("grace"))[0]!.invited).toBe(true);
    expect(await said<unknown[]>(api, "GET", "/invitations")).toHaveLength(1);
    await api.handle("DELETE", new URL(`http://demo.test/api/v1/invitations/${made.id}`), null);
    expect(await said<unknown[]>(api, "GET", "/invitations")).toHaveLength(0);
    expect((await find("grace"))[0]!.invited).toBe(false);
  });
});
