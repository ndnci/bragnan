// The title of a command in French, on purpose. cspell:ignore approfondie rech appro
import { expect, test } from "vitest";
import { commandsOf, matching, taken } from "./commands";

const commands = commandsOf("web").map((words) => ({
  words,
  title: words === "deep" ? "Recherche approfondie" : words,
}));
const found = (text: string) => matching(text, commands).map((c) => c.words);

test("each place has its commands, once", () => {
  expect(commandsOf("web")).toContain("private blank");
  // Alone, it does not say how.
  expect(commandsOf("web")).not.toContain("think");
  expect(commandsOf("phone")).not.toContain("talk");
  for (const place of ["web", "phone", "terminal", "chat"] as const)
    expect(new Set(commandsOf(place)).size).toBe(commandsOf(place).length);
});

test("a slash shows them all, and each letter fewer", () => {
  expect(found("/")).toHaveLength(commands.length);
  expect(found("/pri")).toEqual(["private", "private blank"]);
  expect(found("/private ")).toEqual(["private", "private blank"]);
  expect(found("/THINK d")).toEqual(["think deep"]);
});

test("a command is found by its name in the person's language", () => {
  expect(found("/rech")).toEqual(["deep"]);
  expect(found("/appro")).toEqual(["deep"]);
});

test("a path, a fraction or a message stays a message", () => {
  for (const text of ["/etc/hosts is odd", "/2", "a /deep one", " /deep", "/\nnew", ""])
    expect(found(text)).toEqual([]);
  expect(taken("/etc/hosts is odd", commands)).toBeNull();
  expect(taken("/deeper than that", commands)).toBeNull();
});

test("what follows a command is the message", () => {
  const read = (text: string) => {
    const hit = taken(text, commands);
    return hit && [hit.command.words, hit.rest];
  };
  expect(read("/deep Compare the\nthree")).toEqual(["deep", "Compare the\nthree"]);
  expect(read("/private hello")).toEqual(["private", "hello"]);
  expect(read("/private blank hello")).toEqual(["private blank", "hello"]);
  expect(read("/deep")).toBeNull();
});
