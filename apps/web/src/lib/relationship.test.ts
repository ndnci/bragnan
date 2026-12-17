import { readFileSync } from "node:fs";
import { join } from "node:path";
import { locales } from "@bragnan/i18n";
import { expect, it } from "vitest";
import { RELATIONSHIPS, relationshipLabel, relationshipValue } from "./relationship";

const french: Record<string, string> = { brother: "Frère", friend: "Ami" }; // cspell:ignore frère ami
const t = (key: string) => french[key] ?? key;

it("shows a known relationship in the reader's language and keeps one stored value", () => {
  expect(relationshipLabel("brother", t)).toBe("Frère");
  expect(relationshipLabel("Brother", t)).toBe("Frère");
  expect(relationshipValue("frère", t)).toBe("brother");
});

it("leaves words of one's own alone", () => {
  expect(relationshipLabel("running partner", t)).toBe("running partner");
  expect(relationshipValue("  running partner ", t)).toBe("running partner");
  expect(relationshipValue("", t)).toBe("");
});

it("offers every relationship once in every language", () => {
  for (const locale of locales) {
    const file = join(__dirname, "../../../../packages/i18n/messages", `${locale}.json`);
    const labels = JSON.parse(readFileSync(file, "utf8")).memory.people.relationships;
    expect(Object.keys(labels)).toEqual([...RELATIONSHIPS]);
    expect(new Set(Object.values(labels)).size, locale).toBe(RELATIONSHIPS.length);
  }
});
