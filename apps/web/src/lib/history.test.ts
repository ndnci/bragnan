import { NO_OPTIONS } from "@bragnan/client/requestLimits";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { hrefOf, nextTrail } from "./history";
import { keepNext, takeNext } from "./nextPage";
import { oldLink } from "./oldLinks";
import { HOME, routeOf, type Route } from "./routes";
import { CLOSED, openSubject, useUi } from "./store";

const ID = "018f3a1e-7c2b-7a10-9c3e-5d1f0a2b3c4d";
const at = (path: string) => routeOf(path) as Route;

describe("the address under the path the app is served from", () => {
  it("is a folder in the static demo, and the path itself elsewhere", () => {
    expect(hrefOf("/", "", false)).toBe("/");
    expect(hrefOf("/tasks/board?list=inbox", "", false)).toBe("/tasks/board?list=inbox");
    expect(hrefOf("/", "/demo", true)).toBe("/demo/");
    expect(hrefOf("/tasks/board?list=inbox", "/demo", true)).toBe("/demo/tasks/board/?list=inbox");
  });
});

describe("the way back", () => {
  it("leads to the screen whose button opened this one, over the steps made since", () => {
    const voice = at("/account/voice");
    const voices = at("/admin/voices");
    let trail = nextTrail(voice, voices, null, false);
    expect(trail).toEqual({ from: "/account/voice", steps: 1 });
    trail = nextTrail(voices, at("/admin/memory"), trail, false);
    expect(trail).toEqual({ from: "/account/voice", steps: 2 });
    trail = nextTrail(at("/admin/memory"), at("/admin/server"), trail, true);
    expect(trail).toEqual({ from: "/account/voice", steps: 2 });
  });

  it("is none from the presence screen, and none inside a screen opened from it", () => {
    expect(nextTrail(HOME, at("/tasks"), null, false)).toBeNull();
    expect(nextTrail(at("/tasks"), at("/tasks/board"), null, false)).toBeNull();
    expect(nextTrail(at("/tasks"), HOME, { from: "/calendar", steps: 1 }, false)).toBeNull();
  });
});

describe("where the app is", () => {
  beforeEach(() => useUi.setState(CLOSED));
  const route = () => useUi.getState().route;

  it("goes back to the request that was on the presence screen", () => {
    const ui = useUi.getState();
    ui.openRequest({ id: ID, question: "Q", conversationId: ID });
    ui.openPanel("tasks");
    expect(useUi.getState()).toMatchObject({ panel: "tasks", shown: { panel: "tasks" } });
    ui.setInboxOpen(true);
    expect(route()).toEqual({ panel: null, inbox: true });
    ui.setInboxOpen(false);
    expect(route()).toEqual({ panel: null, request: ID });
    ui.closePanel();
    expect(route()).toEqual({ panel: null, request: ID });
  });

  it.each([
    ["the interpreter", "setInterpreterOpen", { panel: null, interpreter: true }],
    ["a talk", "setTalkOpen", { panel: null, talk: true }],
  ] as const)("closes %s on what was under it", (_, open, over) => {
    const ui = useUi.getState();
    ui[open](true);
    expect(route()).toEqual(over);
    ui[open](false);
    expect(route()).toEqual({ panel: null });
    ui.openRequest({ id: ID, question: "Q", conversationId: ID });
    ui[open](true);
    ui[open](false);
    expect(route()).toEqual({ panel: null, request: ID });
  });

  it("keeps the message being changed over its conversation, and lets go of it elsewhere", () => {
    const ui = useUi.getState();
    const editing = { id: ID, text: "Q", files: [], options: NO_OPTIONS };
    const start = () => {
      ui.openRequest({ id: ID, question: "Q", conversationId: ID });
      ui.setEditing(editing);
    };
    start();
    ui.openPanel("files");
    ui.closePanel();
    expect(useUi.getState().editing).toBe(editing);
    ui.openRequest({ id: ID.replace("018f", "019f"), question: "R", conversationId: ID });
    expect(useUi.getState().editing).toBeNull();
    start();
    ui.go(HOME);
    expect(useUi.getState().editing).toBeNull();
    start();
    ui.draftRequest("Make it an app");
    expect(useUi.getState().editing).toBeNull();
  });

  it("opens what a notification is about", () => {
    for (const [subject, path] of [
      [{ kind: "person", id: ID }, `/memory/people/${ID}`],
      [{ kind: "settings", id: "githubApp" }, "/admin/github-app"],
      [{ kind: "settings", id: "gone" }, "/account/general"],
      [{ kind: "app_draft", id: ID }, `/apps/drafts/${ID}`],
      [{ kind: "inbox_subject", id: ID }, `/inbox/${ID}`],
      [{ kind: "run", id: ID }, `/requests/${ID}`],
      [{ kind: "health" }, "/health"],
    ] as const) {
      expect(openSubject(subject)).toBe(true);
      expect(route(), path).toEqual(at(path));
    }
    expect(openSubject({ kind: "nothing" })).toBe(false);
  });
});

describe("links sent before screens had their own address", () => {
  it("open what they did", () => {
    const old = (query: string) => oldLink(`/?${query}`);
    expect(old(`task=${ID}`)).toBe(`/tasks/${ID}`);
    expect(old(`subject=${ID}`)).toBe(`/inbox/${ID}`);
    expect(old("app=org.example.weather")).toBe("/apps/org.example.weather");
    for (const bad of ["task=../../admin", "task=//evil.example", "other=1", ""])
      expect(old(bad), bad).toBeNull();
    expect(oldLink(`/tasks?task=${ID}`)).toBeNull();
  });
});

describe("the address kept for single sign-on", () => {
  beforeEach(() => {
    const kept = new Map<string, string>();
    vi.stubGlobal("sessionStorage", {
      getItem: (k: string) => kept.get(k) ?? null,
      setItem: (k: string, v: string) => kept.set(k, v),
      removeItem: (k: string) => kept.delete(k),
    });
    return () => vi.unstubAllGlobals();
  });

  it("is used once, for the time of a sign-in, and is one of the app's", () => {
    keepNext("/admin/domains", 0);
    expect(takeNext(60_000)).toBe("/admin/domains");
    expect(takeNext(60_000)).toBeNull();
    keepNext("/admin/domains", 0);
    expect(takeNext(3_600_000)).toBeNull();
    keepNext("https://evil.example/", 0);
    expect(takeNext(0)).toBeNull();
  });
});
