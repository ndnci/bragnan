import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { documentText, type Fiction } from "../../../packages/demo/src/words";
import { RELATIONSHIPS } from "../src/lib/relationship";
import { ABOUT_ME, CARD, LEARNED, PACKING, PEOPLE, REMINDERS, TASKS, TOPICS } from "./history";

const fiction = JSON.parse(
  readFileSync(join(__dirname, "../../../packages/i18n/messages/demo/en.json"), "utf8"),
) as Fiction;

describe("the fictional account", () => {
  it("is in the demo's catalog, word for word, and nothing else is", () => {
    const names = new Set(PEOPLE.map((p) => p.name));
    const known = new Set<string>(RELATIONSHIPS);
    const written = new Set([
      ...TASKS.map(([title]) => title),
      ...PEOPLE.map((p) => p.relationship).filter((r) => !known.has(r)),
      ...ABOUT_ME,
      CARD,
      PACKING.title,
      documentText(PACKING),
      ...Object.values(REMINDERS),
      ...Object.values(LEARNED).flatMap(({ name: _, ...texts }) => Object.values(texts)),
      ...TOPICS.flatMap(({ title, note, memories }) => [
        title,
        ...(note ? [note.title, documentText(note)] : []),
        // People keep their names in every language.
        ...memories.flatMap(([content, ...about]) => [
          content,
          ...about.map(([name]) => name).filter((name) => !names.has(name)),
        ]),
      ]),
    ]);
    // The tables, the pages, the spaces and what fills the days are not recorded: the demo makes them itself, with these words.
    const { tables, pages, life, spaces, home, ...recorded } = fiction;
    for (const [name, words] of Object.entries({ tables, pages, life, spaces, home })) {
      // The places of the map are beside its search, the API beside what it answers.
      const made = [name, "homes", "around", "values", "kept"]
        .map((file) => readFileSync(join(__dirname, `../../../packages/demo/src/${file}.ts`), "utf8"))
        .join("\n");
      const absent = Object.values(words ?? {}).filter((word) => !made.includes(JSON.stringify(word)));
      expect(absent, name).toEqual([]);
    }

    const catalog = Object.values(recorded).flatMap((things) =>
      Object.values(things).flatMap((t) => (typeof t === "string" ? [t] : [t.title, documentText(t)])),
    );
    expect(catalog.sort()).toEqual([...written].sort());
  });
});
