// What has several pages has a list of them, then each in the whole screen (AGENTS.md, Menus): never choices side by side.
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

const root = join(import.meta.dirname, "..");
/** What is chosen side by side, and why it is not a menu. */
const SIDE_BY_SIDE = {
  "(tabs)/files.tsx": "which files the same list shows: a filter",
  "layout-make.tsx": "the moment a layout is drawn for",
  "layouts.tsx": "pictures or drawings of the same layouts",
  "subject/[id].tsx": "how one is told: the value of a setting",
  "ui/files/Choose.tsx": "which files the same list shows: a filter",
  "ui/importing/Before.tsx": "how much is read: the value of a setting",
  "ui/pages/FollowFields.tsx": "a field of a form",
  "ui/pages/MediaTile.tsx": "a field of a form",
  "ui/pages/SharePage.tsx": "with people or on the web: what one share is made of",
  "ui/pages/ValueForm.tsx": "a field of a form",
  "ui/pages/WrittenTile.tsx": "a field of a form",
  "ui/pages/fields.tsx": "a field of a form",
  "ui/pages/files.tsx": "a field of a form",
  "ui/pages/moreFields.tsx": "a field of a form",
  "ui/spaces/Invite.tsx": "by name or by email: what one invitation is made of",
};
/** Tabs made by hand. */
const TABS_BY_HAND = { "ui/answer/texts.tsx": "what an answer says in tabs: a part of a text, not a menu" };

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

test("a screen with several pages has the list of them (ListMenu), never choices side by side", () => {
  assert.ok(files.length > 50);
  assert.deepEqual(having(/<Segments\b/), Object.keys(SIDE_BY_SIDE).sort());
  assert.deepEqual(having(/accessibilityRole=(\{?)"tab(list)?"/), Object.keys(TABS_BY_HAND).sort());
});

test("what opens from a list closes before its screen does", () => {
  const without = files.filter(
    ({ file, text }) =>
      text.includes("<FromMenu") && !text.includes("useWayBack(") && file !== "ui/ListMenu.tsx",
  );
  assert.deepEqual(
    without.map(({ file }) => file),
    [],
  );
});
