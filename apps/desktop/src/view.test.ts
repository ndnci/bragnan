import { expect, it } from "vitest";
import { keysOf, say, shortcutNote } from "./view";

it("says a text with its values, and never something else than text", () => {
  const texts = { home: { waiting: "Open on {host}. {host}!", other: "{unknown}" } };
  expect(say(texts, "home.waiting", { host: "a.example" })).toBe("Open on a.example. a.example!");
  expect(say(texts, "home.other")).toBe("{unknown}");
  expect(say(texts, "home.missing")).toBe("home.missing");
  expect(say(texts, "home")).toBe("home");
});

it("writes keys as they are on the keyboard", () => {
  expect(keysOf("CommandOrControl+Shift+Space", false)).toBe("Ctrl + Shift + Space");
  expect(keysOf("CommandOrControl+Shift+Space", true)).toBe("⌘ ⇧ Space");
});

it("explains a shortcut that does not work", () => {
  expect(shortcutNote("taken")).toBe("options.shortcutTaken");
  expect(shortcutNote("works")).toBe("options.shortcutHelp");
});
