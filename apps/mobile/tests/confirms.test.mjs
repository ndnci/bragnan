// What one press does not undo is asked first (AGENTS.md, Confirmations).
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

const root = join(import.meta.dirname, "..");
/** Deletes at once, and why. */
const AT_ONCE = {
  "outside.tsx": "a code that the watch did not use in time: nobody has it",
  "(tabs)/files.tsx": "a file goes to the trash: the Trash view takes it back with one press",
  "subject/[id].tsx": "puts a notification away, as the web does",
  "ui/McpProposal.tsx": "says no to a proposal: nothing changes",
};

test("a screen that deletes something asks first", () => {
  const found = ["app", "src"].flatMap((dir) =>
    readdirSync(join(root, dir), { recursive: true })
      .filter((file) => file.endsWith(".tsx"))
      .filter((file) => {
        const text = readFileSync(join(root, dir, file), "utf8");
        // A button with its own words for "no" comes with the one that deletes.
        return text.includes(".DELETE(") && !/style: "cancel"/.test(text);
      }),
  );
  assert.deepEqual(found, Object.keys(AT_ONCE));
});
