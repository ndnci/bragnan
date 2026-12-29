import { describe, expect, it } from "vitest";
import { closest } from "./api";

describe("what is described to the demo", () => {
  const screens = [
    { id: "home", text: "Home screen: messages, hours, without a menu" },
    { id: "work", text: "Work: hours and messages, without a limit" },
    { id: "notifications", text: "Notifications: quiet hours" },
  ];
  it("is what has its rare words, not what has the most of them", () => {
    expect(closest("quiet hours without messages at night", screens)[0]?.id).toBe("notifications");
  });
  it("is nothing without a word in common", () => {
    expect(closest("a robot", screens)).toEqual([]);
  });
});
