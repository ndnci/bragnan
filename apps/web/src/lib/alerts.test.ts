import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { expect, it } from "vitest";

const COLOR = "(danger|warn|red-\\d+|orange-\\d+|yellow-\\d+)\\b";
/** A text or a block in the colour of a warning or an error, or that says it is one. */
const BY_HAND = new RegExp(
  `<(p|div|section|span|small|strong|li)\\b[^>]*?(\\btext-${COLOR}|role="alert")`,
  "g",
);
/** The mark of a warning drawn beside a text; the one of an `Alert` is given to it, and has its colour. */
const MARKS = new RegExp(`<Icon(Alert\\w+|Exclamation\\w+)\\b[^>]*?\\btext-${COLOR}`, "g");
/** The same with the texts of Mantine. */
const TEXTS = /<(Text|Title)\b[^>]*?\bc="(red|orange|yellow)\b/g;

/**
 * Not a message: a mark or a chip that shows a state, with its words beside it or in its tooltip. Or a line of the terminal itself, which
 * answers there as `sudo` does (ADR-0284).
 */
const STATES: Record<string, string> = {
  "components/composer/ModelChip.tsx": "the chip of the model of the next message",
  "components/pages/server.tsx": "the mark of the checks of the server, beside their number",
  "components/panels/PermissionsSettings.tsx": "the mark of a switch that lets everything through",
  "components/panels/agentImport/ImportCards.tsx": "the mark of a card whose list is cut",
  "components/panels/server/WorkInProgress.tsx": "the clock beside a job that is late",
  "components/terminal/TerminalPrompt.tsx": "the line of the terminal that says the code is wrong",
};

function byHand(dir: string, root = dir): [string, number][] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry): [string, number][] => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return byHand(path, root);
    if (!entry.name.endsWith(".tsx")) return [];
    const text = readFileSync(path, "utf8");
    const found = [BY_HAND, MARKS, TEXTS].flatMap((what) => [...text.matchAll(what)]).length;
    return found ? [[relative(root, path), found]] : [];
  });
}

it("every Alert is the one of components/Alert.tsx, which has a mark (AGENTS.md, Alerts)", () => {
  const root = join(__dirname, "..");
  const theirs = readdirSync(root, { recursive: true, encoding: "utf8" })
    .filter((file) => file.endsWith(".tsx") && file !== join("components", "Alert.tsx"))
    .filter((file) =>
      /import \{[^}]*\bAlert\b[^}]*\} from "@mantine\/core"/.test(readFileSync(join(root, file), "utf8")),
    );
  expect(theirs).toEqual([]);
});

it("what went wrong or needs care is said in an Alert (AGENTS.md, Alerts)", () => {
  const found = byHand(join(__dirname, ".."));
  expect(found).toEqual(Object.keys(STATES).map((file) => [file, 1]));
});
