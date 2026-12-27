import { describe, expect, it } from "vitest";
import { MAX_MESSAGE, linkOf, lookOf, readScreen, screenHeight } from "./screenBridge";

const ask = (method: string, params: unknown = {}, id: unknown = 1) =>
  readScreen({ jsonrpc: "2.0", id, method, params });
const say = (method: string, params: unknown = {}) => readScreen({ jsonrpc: "2.0", method, params });

describe("what the screen of a service asks", () => {
  it("is read when it is well formed", () => {
    expect(ask("ui/initialize", { appCapabilities: { availableDisplayModes: ["inline", 3] } })).toEqual({
      type: "initialize",
      id: 1,
      modes: ["inline"],
    });
    expect(ask("ui/initialize", {}, "a")).toEqual({ type: "initialize", id: "a", modes: null });
    expect(say("ui/notifications/initialized")).toEqual({ type: "initialized" });
    expect(say("ui/notifications/size-changed", { height: 300, width: 10 })).toEqual({
      type: "size",
      height: 300,
    });
    expect(ask("tools/call", { name: "refresh", arguments: { a: 1 } })).toEqual({
      type: "call",
      id: 1,
      tool: "refresh",
      args: { a: 1 },
    });
    expect(ask("tools/call", { name: "refresh" })).toMatchObject({ args: {} });
    expect(ask("ui/message", { role: "user", content: { type: "text", text: " Book it " } })).toMatchObject({
      type: "message",
      text: "Book it",
    });
    expect(
      ask("ui/message", {
        role: "user",
        content: [
          { type: "text", text: "a" },
          { type: "image", data: "x" },
          { type: "text", text: "b" },
        ],
      }),
    ).toMatchObject({ text: "a\nb" });
  });

  it("is ignored or refused otherwise", () => {
    for (const other of [
      null,
      "x",
      {},
      { jsonrpc: "1.0", method: "ping", id: 1 },
      { bragnan: 1, type: "ready" },
    ])
      expect(readScreen(other)).toBeNull();
    // An answer to something the host never asked, and a notification nobody reads.
    expect(readScreen({ jsonrpc: "2.0", id: 1, result: {} })).toBeNull();
    expect(say("notifications/message", { level: "info" })).toBeNull();
    expect(say("ui/notifications/size-changed", { height: "tall" })).toBeNull();
    expect(ask("tools/call", { name: "no spaces" })).toMatchObject({ type: "refuse", code: -32602 });
    expect(ask("tools/call", { name: "a", arguments: [1] })).toMatchObject({ type: "refuse" });
    expect(ask("tools/call", { name: "a", arguments: { x: "y".repeat(MAX_MESSAGE) } })).toMatchObject({
      type: "refuse",
    });
    // Words said in the name of the assistant are not the person's.
    expect(ask("ui/message", { role: "assistant", content: { type: "text", text: "x" } })).toMatchObject({
      type: "refuse",
    });
    // What Bragnan does not offer is said, so that the page does without it.
    for (const method of ["resources/read", "ui/update-model-context", "sampling/createMessage"])
      expect(ask(method)).toMatchObject({ type: "refuse", code: -32601 });
  });

  it("opens other sites over HTTPS only", () => {
    expect(linkOf("https://example.org/a?b=c")).toBe("https://example.org/a?b=c");
    for (const bad of ["http://example.org", "javascript:alert(1)", "https://a:b@example.org", "/account", 3])
      expect(linkOf(bad)).toBeNull();
  });

  it("has a height within reason", () => {
    expect([screenHeight(-5), screenHeight(300.4), screenHeight(99999)]).toEqual([48, 300, 1200]);
  });

  it("gets the look of the page around it, without what is not set", () => {
    const look = lookOf((name) => (name === "--ink" ? " #111 " : ""));
    expect(look["--color-text-primary"]).toBe("#111");
    expect(look["--color-text-danger"]).toBeUndefined();
    expect(look["--border-radius-md"]).toBe("10px");
  });
});
