import { describe, expect, it } from "vitest";
import { frameHeight, parseRequest } from "./bridge";

describe("app bridge", () => {
  it("accepts only well-formed messages of protocol 1", () => {
    expect(parseRequest({ bragnan: 1, type: "ready" })).toEqual({ type: "ready" });
    expect(parseRequest({ bragnan: 1, type: "call", id: "c1", tool: "habit_summary" })).toEqual({
      type: "call",
      id: "c1",
      tool: "habit_summary",
      args: {},
    });
    expect(parseRequest({ bragnan: 2, type: "ready" })).toBeNull();
    expect(parseRequest("ready")).toBeNull();
    expect(parseRequest(null)).toBeNull();
    expect(parseRequest({ bragnan: 1, type: "navigate", url: "/" })).toBeNull();
  });

  it("refuses odd tool names, ids and arguments", () => {
    const call = (extra: object) => parseRequest({ bragnan: 1, type: "call", id: "c1", tool: "t", ...extra });
    expect(call({ tool: "app_other_tool!" })).toBeNull();
    expect(call({ tool: "../admin" })).toBeNull();
    expect(call({ id: "x".repeat(65) })).toBeNull();
    expect(call({ id: 3 })).toBeNull();
    expect(call({ args: [1, 2] })).toBeNull();
    expect(call({ args: "text" })).toBeNull();
    expect(call({ args: { big: "x".repeat(70_000) } })).toBeNull();
    const cyclic: Record<string, unknown> = {};
    cyclic.self = cyclic;
    expect(call({ args: cyclic })).toBeNull();
  });

  it("bounds the frame height", () => {
    expect(frameHeight(10)).toBe(160);
    expect(frameHeight(480.4)).toBe(480);
    expect(frameHeight(1e9)).toBe(1600);
  });
});
