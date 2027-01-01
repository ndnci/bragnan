import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { expect, it } from "vitest";

/** Where tabs are made, and why (AGENTS.md, Menus). Everything else with several pages uses `SideTabs`. */
const MADE: Record<string, string> = {
  "components/SideTabs.tsx": "the menu itself",
  "components/panels/SideMenu.tsx":
    "the menu of My Bragnan and of Administration, with its groups and its pages",
  "components/answer/views/texts.tsx": "what an answer says in tabs: a part of a text, not a menu",
};

const src = join(__dirname, "..");
const files = readdirSync(src, { recursive: true, encoding: "utf8" })
  .filter((f) => f.endsWith(".tsx"))
  .map((f) => ({ file: relative(src, join(src, f)), text: readFileSync(join(src, f), "utf8") }));

/** Tabs of Mantine, or made by hand. */
const TABS = /<Tabs\b|\bTabs\.(List|Tab|Panel)\b|role="tab(list)?"/;

it("makes every menu with pages the same way: beside on a wide screen, a list on a phone", () => {
  expect(files.length).toBeGreaterThan(50);
  const wrong = files.filter(({ file, text }) => TABS.test(text) && !(file in MADE)).map(({ file }) => file);
  expect(wrong, "use SideTabs (components/SideTabs.tsx) instead").toEqual([]);
});

it("names only files that still make tabs", () => {
  const still = files.filter(({ text }) => TABS.test(text)).map(({ file }) => file);
  expect(Object.keys(MADE).filter((file) => !still.includes(file))).toEqual([]);
});

it("knows tabs when it sees them", () => {
  expect(TABS.test('<Tabs value="a">')).toBe(true);
  expect(TABS.test('<div role="tablist">')).toBe(true);
  expect(TABS.test("<SideTabs label={name}>")).toBe(false);
  expect(TABS.test('<Table role="table">')).toBe(false);
});
