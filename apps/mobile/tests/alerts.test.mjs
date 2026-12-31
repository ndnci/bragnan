// What went wrong or needs care is a `Notice` (AGENTS.md, Alerts), never only words in a colour.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

const root = join(import.meta.dirname, "..");
/** Not messages: a date gone by on the line of a task; the star of a field that must be filled, and the stars of a rating. */
const SIGNS = ["ui/TaskRow.tsx", "ui/answer/Map.tsx", "ui/answer/asks.tsx"];
const BY_HAND = [
  /<Note\b[^>]*\btone=(\{[^}]*)?["'](danger|warn)/g,
  /<Text\b[^>]*\bcolor: (t|theme)\.(danger|warn)\b/g,
];

test("no warning or error is only words in a colour", () => {
  const found = ["app", "src"].flatMap((dir) =>
    readdirSync(join(root, dir), { recursive: true })
      .filter((file) => file.endsWith(".tsx"))
      .filter((file) => {
        const text = readFileSync(join(root, dir, file), "utf8");
        return BY_HAND.some((what) => text.match(what));
      }),
  );
  assert.deepEqual(found, SIGNS);
});
