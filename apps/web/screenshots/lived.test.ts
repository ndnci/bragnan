import { readFileSync } from "node:fs";
import { join } from "node:path";
import openapi from "@bragnan/sdk/openapi.json";
import { describe, expect, it } from "vitest";
import { DemoApi } from "../../../packages/demo/src/api";
import { Contract, type ApiDocument, type Item } from "../../../packages/demo/src/contract";
import type { DemoAccount } from "../../../packages/demo/src/types";
import { translator, type DemoTexts, type Fiction } from "../../../packages/demo/src/words";
import { FOLDERS, PACKING, REMINDERS, TASKS } from "./history";
import { withFiles, withInbox } from "./lived";

const document: ApiDocument = openapi;
const contract = new Contract(document);
const AT = "2026-04-20T10:00:00.000Z";
const blank = (schema: string) => contract.blank(contract.schema(schema)) as Item;
const recorded = (body: unknown) => ({ status: 200, type: "application/json", body: JSON.stringify(body) });

/** What the recorder reads of the instance, as far as this is about. */
const account: DemoAccount = {
  responses: {
    "GET /api/v1/me": recorded({
      ...blank("MeResponse"),
      user: { id: "u1", locale: "en" },
      workspaces: [{ id: "w1" }],
    }),
    "GET /api/v1/tasks?place=all": recorded(
      TASKS.map(([title, status], i) => ({ ...blank("TaskRow"), id: `t${i}`, title, status })),
    ),
    "GET /api/v1/files?workspace_id=w1": recorded({ workspace_id: "w1", path: [], folders: [], files: [] }),
    "GET /api/v1/files?trash=true&workspace_id=w1": recorded({
      workspace_id: "w1",
      path: [],
      folders: [],
      files: [],
    }),
    "GET /api/v1/files/usage": recorded({ used: 0, quota: 1000, in_trash: 0 }),
    "GET /api/v1/tools": recorded({
      ...blank("ToolsView"),
      tools: [{ ...blank("ToolDto"), name: "delete_task", risk: "sensitive", can_allow: true }],
    }),
  },
};
const lived = withInbox(withFiles(account, AT), AT, "r1");

const words = (locale: string) => {
  const read = (path: string) =>
    JSON.parse(readFileSync(join(__dirname, "../../../packages/i18n/messages", path), "utf8")) as unknown;
  return {
    demo: (read(`${locale}.json`) as { demo: DemoTexts }).demo,
    fiction: read(`demo/${locale}.json`) as Fiction,
  };
};

function open(shown?: (text: string) => string) {
  const api = new DemoApi(lived, [], AT, {
    contract: document,
    unknownReply: () => "",
    now: Date.parse(AT),
    shown,
  });
  const ask = async <T = Item>(method: string, path: string, input?: unknown) => {
    const body = typeof input === "string" ? input : input === undefined ? null : JSON.stringify(input);
    const answer = api.handle(method, new URL(`http://demo.test/api/v1${path}`), body);
    expect(answer.ok, `${method} ${path}: ${answer.status}`).toBe(true);
    const text = await answer.text();
    return (answer.headers.get("content-type")?.includes("json") ? JSON.parse(text) : text) as T;
  };
  return { api, ask };
}

type Listing = { folders: { id: string; name: string }[]; files: { id: string; name: string }[] };
const names = (all: { name: string }[]) => all.map((x) => x.name);

describe("what is put in the account with history", () => {
  it("has the shape the API promises", () => {
    const made = Object.entries(lived.responses).filter(([k]) => !(k in account.responses));
    expect(made.length).toBeGreaterThan(20);
    for (const [k, { type, body }] of made) {
      if (type !== "application/json") continue;
      const answer = contract.find("GET", k.split(" ")[1]!.split("?")[0]!)?.answer;
      expect(answer, k).toBeTruthy();
      expect(contract.problem(answer!, JSON.parse(body)), k).toBeNull();
    }
  });
});

describe("the files", () => {
  it("are in their folders, asked with or without the workspace", async () => {
    const { ask } = open();
    const root = await ask<Listing>("GET", "/files");
    expect(names(root.folders)).toEqual(FOLDERS.map((f) => f.name).sort());
    expect(root.files).toEqual([]);
    const trip = root.folders.find((f) => f.name === FOLDERS[0]!.name)!;
    const inside = ["Lisbon, day by day.md", "Packing list.md", "Words for the trip.md"];
    for (const query of [`folder_id=${trip.id}`, `folder_id=${trip.id}&workspace_id=w1`]) {
      const listing = await ask<Listing>("GET", `/files?${query}`);
      expect(names(listing.files)).toEqual(inside);
      expect(listing.folders).toEqual([]);
    }
    expect(names((await ask<Listing>("GET", "/files?favorites=true&workspace_id=w1")).files)).toEqual([
      inside[0],
    ]);
  });

  it("are found from the root, and open in the language of the page", async () => {
    const [en, fr] = [words("en"), words("fr")];
    const { ask } = open(translator(en, fr));
    const packing = fr.fiction.files!.packing as { title: string; text: string };
    const root = names((await ask<Listing>("GET", "/files")).folders);
    expect(root).toEqual([...root].sort((a, b) => a.toLowerCase().localeCompare(b.toLowerCase())));
    expect(root).toContain(fr.fiction.topics!.garden);
    const search = `/files?q=${encodeURIComponent(packing.title)}&workspace_id=w1`;
    const { files, folders } = await ask<Listing>("GET", search);
    expect(names(files)).toEqual([`${packing.title}.md`]);
    expect(folders).toEqual([]);
    expect(await ask<string>("GET", `/files/${files[0]!.id}/content?version=1`)).toBe(
      `# ${packing.title}\n\n${packing.text}`,
    );
  });

  it("move, go to the trash and come back", async () => {
    const { ask } = open();
    const root = await ask<Listing>("GET", "/files");
    const [garden, house] = [root.folders[0]!, root.folders[1]!];
    const inside = async (id: string) => names((await ask<Listing>("GET", `/files?folder_id=${id}`)).files);
    const [plan] = (await ask<Listing>("GET", `/files?folder_id=${garden.id}`)).files;
    await ask("PATCH", `/files/${plan!.id}`, { folder_id: house.id, name: "Plan.md" });
    expect(await inside(garden.id)).toEqual([]);
    expect(await inside(house.id)).toEqual(["Plan.md", "Three quotes for the roof.md"]);
    await ask("PATCH", `/files/${plan!.id}`, { folder_id: null });
    expect(names((await ask<Listing>("GET", "/files")).files)).toEqual(["Plan.md"]);

    await ask("DELETE", `/files/${plan!.id}`);
    const trash = async () => names((await ask<Listing>("GET", "/files?trash=true&workspace_id=w1")).files);
    expect(await trash()).toEqual(["Plan.md"]);
    expect((await ask<Listing>("GET", "/files")).files).toEqual([]);
    expect((await ask("GET", "/files/usage")).in_trash).toBeGreaterThan(0);
    await ask("POST", `/files/${plan!.id}/restore`);
    expect(names((await ask<Listing>("GET", "/files")).files)).toEqual(["Plan.md"]);
    await ask("DELETE", `/files/${plan!.id}`);
    expect(await ask("POST", "/files/trash/empty")).toEqual({ files: 1 });
    expect(await trash()).toEqual([]);
  });

  it("a text saved is a new version, and another file is refused", async () => {
    const { api, ask } = open();
    const { files } = await ask<Listing>("GET", `/files?q=packing`);
    const { id, name } = files[0]!;
    const saved = await ask("POST", `/files/upload?name=${name}&replace=${id}&base=1`, "An umbrella, é.");
    expect(saved).toMatchObject({ id, current_version: 2, versions: 2, size: 16 });
    expect(await ask<string>("GET", `/files/${id}/content?version=2`)).toBe("An umbrella, é.");
    expect(await ask<string>("GET", `/files/${id}/content?version=1`)).toContain(PACKING.text);
    expect(await ask("GET", `/files/${id}/versions`)).toMatchObject([{ version: 2 }, { version: 1 }]);
    await ask("POST", `/files/${id}/versions/1/restore`);
    expect(await ask<string>("GET", `/files/${id}/content`)).toContain(PACKING.text);
    expect(await ask("GET", `/files/${id}/versions`)).toHaveLength(3);
    const sent = api.handle("POST", new URL("http://demo.test/api/v1/files/upload?name=a.txt"), "private");
    expect(sent.status).toBe(403);
  });
});

describe("the inbox", () => {
  const waiting = (ask: ReturnType<typeof open>["ask"]) => ask<{ id: string }[]>("GET", "/approvals");

  it("allows what was asked at the same time, and does it", async () => {
    const { ask } = open();
    const asked = await waiting(ask);
    expect(asked).toHaveLength(TASKS.filter(([, status]) => status === "done").length);
    const decided = await ask("POST", `/approvals/${asked[0]!.id}/decide`, { approve: true, all: true });
    expect(decided).toMatchObject({ status: "approved", remember: "once" });
    expect(await waiting(ask)).toEqual([]);
    expect(await ask("GET", "/notifications/count")).toEqual({
      unread: 2,
      pending_approvals: 0,
      pending_proposals: 0,
    });
    const left = await ask<{ status: string }[]>("GET", "/tasks?place=all");
    expect(left.some((t) => t.status === "done")).toBe(false);
  });

  it("refuses one of them, and does nothing", async () => {
    const { ask } = open();
    const [first] = await waiting(ask);
    const no = await ask("POST", `/approvals/${first!.id}/decide`, { approve: false, all: false });
    expect(no).toMatchObject({ status: "denied" });
    expect(await waiting(ask)).toHaveLength(1);
    const tasks = await ask<unknown[]>("GET", "/tasks?place=all");
    expect(tasks).toHaveLength(TASKS.length);
  });

  it("allowed for good, the tool asks no more", async () => {
    const { ask } = open();
    const [first] = await waiting(ask);
    await ask("POST", `/approvals/${first!.id}/decide`, { approve: true, all: true, remember: "always" });
    expect(await ask("GET", "/tools")).toMatchObject({
      tools: [{ name: "delete_task", effective: "allow" }],
    });
  });

  it("counts what is read, one subject at a time or all", async () => {
    const { ask } = open();
    type Subject = { id: string; key: string; unread: number; last_title: string };
    const subjects = () => ask<Subject[]>("GET", "/subjects");
    const [tasks, reminders] = await subjects();
    expect([tasks!.unread, reminders!.unread, reminders!.last_title]).toEqual([1, 1, REMINDERS.library]);
    expect(await ask("POST", `/subjects/${tasks!.id}/read`)).toEqual({ updated: 1 });
    expect((await subjects()).map((s) => s.unread)).toEqual([0, 1]);
    const list = `/notifications?limit=100&subject=${reminders!.id}`;
    const { items } = await ask<{ items: { id: string }[] }>("GET", list);
    await ask("DELETE", `/notifications/${items[0]!.id}`);
    expect(await subjects()).toMatchObject([{ unread: 0 }, { unread: 0, last_title: REMINDERS.cake }]);
    expect(await ask("POST", "/notifications/read", {})).toEqual({ updated: 0 });
    expect(await ask("GET", "/notifications/count")).toMatchObject({ unread: 0 });
  });

  it("says it all in the language of the page", async () => {
    const [en, fr] = [words("en"), words("fr")];
    const { ask } = open(translator(en, fr));
    const [first] = await ask<{ title: string; summary: string }[]>("GET", "/approvals");
    // The app has the name of the action in its own words (packages/client/src/asked.ts).
    expect(first!.summary).toBe(`${first!.title}: ${fr.fiction.tasks!.seeds as string}`);
    const [tasks, reminders] = await ask<{ last_title: string }[]>("GET", "/subjects");
    expect(tasks!.last_title).toBe(fr.fiction.tasks!.plumber);
    expect(reminders!.last_title).toBe(fr.fiction.reminders!.library);
  });
});
