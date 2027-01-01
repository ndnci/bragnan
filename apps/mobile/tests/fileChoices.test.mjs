// A file is asked for the same way everywhere (AGENTS.md, Files): on this phone, or among those of Bragnan.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

const root = join(import.meta.dirname, "..");
/** Asks the phone for a file by itself, and why. */
const OWN_WAY = {
  "(tabs)/files.tsx": "Files itself, where they are sent",
  "ui/TerminalFiles.tsx": "the photos of the phone, beside the chooser",
  "ui/composer/Composer.tsx": "what goes with a message",
  "ui/files/Choose.tsx": "the chooser itself",
  "ui/waysOut/WayOutForm.tsx": "the configuration of a VPN holds its keys: never in Files",
};
/** Reads the list of files or folders, and why it is not to choose one. */
const READS = {
  "(tabs)/files.tsx": "Files itself",
  "ui/files/Choose.tsx": "the chooser itself",
  "ui/pages/files.tsx": "shows a folder on a page",
  "ui/pages/more.tsx": "shows the pictures of a folder on a page",
  "ui/pages/things.tsx": "shows the latest files on a page",
};

const files = ["app", "src"].flatMap((dir) =>
  readdirSync(join(root, dir), { recursive: true })
    .filter((file) => file.endsWith(".tsx"))
    .map((file) => ({ file, text: readFileSync(join(root, dir, file), "utf8") })),
);
const having = (what) =>
  files
    .filter(({ text }) => what.test(text))
    .map(({ file }) => file)
    .sort();

test("a file of Bragnan can be given wherever one is asked for (GiveSheet, ChooseFile)", () => {
  assert.ok(files.length > 50);
  assert.deepEqual(having(/\b(pickFiles|pickPhotos)\b/), Object.keys(OWN_WAY).sort());
});

test("a file or a folder is chosen by going through them, never in a list of its own (ChooseFile)", () => {
  assert.deepEqual(having(/\.GET\("\/api\/v1\/(files|folders)"/), Object.keys(READS).sort());
});
