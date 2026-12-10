import { describe, expect, it } from "vitest";
import { handoverReason, keyFor } from "./liveBrowser";

const key = (
  key: string,
  mods: Partial<{ ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean }> = {},
) => keyFor({ key, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...mods });

describe("live view keys", () => {
  it("types characters and names the other keys", () => {
    expect(key("a")).toEqual({ text: "a" });
    expect(key("é")).toEqual({ text: "é" });
    expect(key("A", { shiftKey: true })).toEqual({ text: "A" });
    expect(key(" ")).toEqual({ key: "Space" });
    expect(key("Enter")).toEqual({ key: "Enter" });
    expect(key("Tab", { shiftKey: true })).toEqual({ key: "Shift+Tab" });
    expect(key("a", { ctrlKey: true })).toEqual({ key: "Control+a" });
    expect(key("F5")).toEqual({ key: "F5" });
    expect(key("Shift", { shiftKey: true })).toBeNull();
    expect(key("Dead")).toBeNull();
  });
});

describe("handover reason", () => {
  it("reads the reason from the approval's summary", () => {
    expect(handoverReason('Hand the browser to the person: {"reason":"Sign in to your bank"}')).toBe(
      "Sign in to your bank",
    );
    expect(handoverReason("Something else")).toBe("Something else");
  });
});
