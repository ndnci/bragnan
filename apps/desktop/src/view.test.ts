import { expect, it } from "vitest";
import { about, beingMade, keysOf, say, shortcutNote } from "./view";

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
  expect(shortcutNote("off", "options.askHelp")).toBe("options.askHelp");
});

it("tells one question from the next", () => {
  const offered = { host: "a.example", fingerprint: "SHA256:x" };
  const waiting = { host: "a.example", address: "https://a.example", page: "https://a.example/connect" };
  const all = [
    { offered: null, waiting: null },
    { offered: null, waiting },
    { offered, waiting: null },
    { offered: { ...offered, fingerprint: "SHA256:y" }, waiting: null },
  ];
  expect(new Set(all.map(about)).size).toBe(all.length);
});

it("asks for no other address while the Bragnan of this computer is being made", () => {
  expect((["restart", "account"] as const).every((is) => beingMade({ is }))).toBe(true);
  expect(beingMade({ is: "failed", why: "here", said: null })).toBe(true);
  expect((["none", "running", "stopped"] as const).some((is) => beingMade({ is }))).toBe(false);
});
