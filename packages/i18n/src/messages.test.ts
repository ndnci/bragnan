import { parse } from "@formatjs/icu-messageformat-parser";
import { describe, expect, it } from "vitest";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { locales } from "./index";
import { withLimits } from "./limits";

type Tree = { [k: string]: string | Tree };

function* messages(tree: Tree, prefix = ""): Generator<[string, string]> {
  for (const [k, v] of Object.entries(tree)) {
    if (typeof v === "string") yield [prefix + k, v];
    else yield* messages(v, `${prefix}${k}.`);
  }
}

const load = (app: string, locale: string) =>
  [
    ...messages(
      withLimits(
        JSON.parse(readFileSync(join(__dirname, "..", "messages", app, `${locale}.json`), "utf8")) as Tree,
        locale,
      ),
    ),
  ] as [string, string][];

/** What a message expects from its caller: variables and rich-text tags, inside every plural branch. */
function needs(message: string): string[] {
  const found = new Set<string>();
  const walk = (nodes: ReturnType<typeof parse>) => {
    for (const n of nodes) {
      if (n.type === 0 || n.type === 7) continue; // plain text, or # in a plural
      found.add(n.type === 8 ? `<${n.value}>` : n.value);
      if (n.type === 8) walk(n.children);
      if (n.type === 5 || n.type === 6) for (const o of Object.values(n.options)) walk(o.value);
    }
  };
  walk(parse(message));
  return [...found].sort();
}

// A broken message only shows in the browser console, and its key is displayed instead of the text.
for (const app of ["", "mobile", "extension", "desktop", "demo"]) {
  describe(`${app || "web"} messages`, () => {
    const english = new Map(load(app, "en"));
    for (const locale of locales) {
      it(`${locale}: every message is valid and expects the same values as English`, () => {
        const broken: string[] = [];
        for (const [key, message] of load(app, locale)) {
          try {
            expect(needs(message), key).toEqual(needs(english.get(key) ?? ""));
          } catch (e) {
            broken.push(`${key}: ${(e as Error).message.split("\n")[0]}`);
          }
        }
        expect(broken).toEqual([]);
      });

      it(`${locale}: arrows are icons, not characters`, () => {
        const arrows = load(app, locale).filter(([, m]) => /[←-⇿➔-➾]/u.test(m));
        expect(arrows.map(([k]) => k)).toEqual([]);
      });
    }
  });
}

// The desktop app tells people which button to press in the web app: the words have to be the same.
describe("what the desktop app says of the web app", () => {
  const said = [
    ["home.waiting", "pairing.connect.connect"],
    ["errors.other_kind", "settings.tabs.sessions"],
    ["errors.other_kind", "pairing.kinds.desktop"],
    ["errors.left_there", "settings.tabs.computers"],
  ] as const;
  for (const locale of locales) {
    it(`${locale}: names it as it is written there`, () => {
      const [web, desktop] = [new Map(load("", locale)), new Map(load("desktop", locale))];
      const other = said.filter(([text, name]) => !desktop.get(text)?.includes(web.get(name) ?? "?"));
      expect(other).toEqual([]);
    });
  }
});
