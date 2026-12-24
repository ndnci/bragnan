import { describe, expect, it } from "vitest";
import { topicWays } from "@bragnan/client/topic";
import { wayOfKey } from "./topicWays";

const topic = ["a", "b", "c"].map((run_id) => ({ run_id }));
const key = (k: string, more = {}) => ({
  key: k,
  shiftKey: false,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  defaultPrevented: false,
  target: null,
  ...more,
});

describe("the ways through a topic", () => {
  it("stop at its ends", () => {
    expect(topicWays(topic, "a")).toEqual({
      first: undefined,
      previous: undefined,
      next: { run_id: "b" },
      last: { run_id: "c" },
    });
    expect(topicWays(topic, "b")).toEqual({
      first: { run_id: "a" },
      previous: { run_id: "a" },
      next: { run_id: "c" },
      last: { run_id: "c" },
    });
    expect(topicWays(topic, "z")).toBeNull();
  });

  it("follow the arrows, the other way round from right to left", () => {
    expect(wayOfKey(key("ArrowRight"), false)).toBe("next");
    expect(wayOfKey(key("ArrowRight"), true)).toBe("previous");
    expect(wayOfKey(key("ArrowLeft", { shiftKey: true }), false)).toBe("first");
    expect(wayOfKey(key("ArrowLeft", { altKey: true }), false)).toBeNull();
    expect(wayOfKey(key("Home"), false)).toBeNull();
  });

  it("leave the arrows to a field", () => {
    const field = { closest: (selector: string) => (selector.includes("input") ? field : null) };
    expect(wayOfKey(key("ArrowRight", { target: field }), false)).toBeNull();
  });
});
