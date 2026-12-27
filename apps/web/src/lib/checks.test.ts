import { describe, expect, it } from "vitest";
import { TOOL_GROUPS } from "@bragnan/client/tools";
import { argsOf, CHECK_EXAMPLES, type CheckExample } from "./checks";

const refuse = (why?: string) => ({ refuse: String(why ?? "") });
const ask = (why?: string) => ({ ask: String(why ?? "") });

/** Runs an example as the server does, without its limits. */
function run(id: CheckExample["id"], action: object, result = "") {
  const { code } = CHECK_EXAMPLES.find((e) => e.id === id)!;
  const has = `typeof before === "function" ? before(action) : after(action, result)`;
  return new Function("refuse", "ask", "action", "result", `${code}; return ${has};`)(
    refuse,
    ask,
    action,
    result,
  ) as unknown;
}

const now = (time: string) => ({ date: "2026-12-26", time, weekday: 6 });

describe("the ready checks", () => {
  it("name actions that exist", () => {
    const all = Object.values(TOOL_GROUPS).flat() as string[];
    for (const e of CHECK_EXAMPLES) for (const t of [...e.tools, e.trial.tool]) expect(all).toContain(t);
  });

  it("refuse an email outside one's own addresses", () => {
    expect(run("ours", { args: { to: ["Bob <bob@Example.org>"] } })).toBeUndefined();
    expect(run("ours", { args: { to: ["bob@example.org"], cc: ["ana@example.com"] } })).toEqual(
      refuse("ana@example.com"),
    );
  });

  it("ask at night before something leaves", () => {
    expect(run("night", { effect: "external", now: now("23:10") })).toEqual(ask("23:10"));
    expect(run("night", { effect: "external", now: now("06:59") })).toEqual(ask("06:59"));
    expect(run("night", { effect: "external", now: now("07:00") })).toBeUndefined();
    expect(run("night", { effect: "read", now: now("23:10") })).toBeUndefined();
  });

  it("ask when nobody asked just now", () => {
    expect(run("alone", { effect: "write", by_itself: true })).toEqual(ask());
    expect(run("alone", { effect: "write", by_itself: false })).toBeUndefined();
  });

  it("keep words here", () => {
    const args = { body: "About project falcon." };
    expect(run("words", { effect: "external", args })).toEqual(refuse("Project Falcon"));
    expect(run("words", { effect: "write", args })).toBeUndefined();
  });

  it("hide long numbers", () => {
    expect(run("numbers", {}, "Card 4242 4242 4242 4242, order 1207.")).toBe("Card […], order 1207.");
  });
});

it("reads the arguments of an action", () => {
  expect(argsOf(" ")).toEqual({});
  expect(argsOf('{"to":["a"]}')).toEqual({ to: ["a"] });
  expect(argsOf("[1]")).toBeNull();
  expect(argsOf("{to")).toBeNull();
});
