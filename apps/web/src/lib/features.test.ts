// Words of a French screen. cspell:ignore Navigateur
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import contract from "../../../../contracts/features.json";
import type { InstanceFeature } from "./api";
import { FEATURE_GROUPS, shownFeatures, wordsOf } from "./features";
import { menuItems } from "./menu";
import { settingsTabs } from "./settingsTabs";

const texts = JSON.parse(readFileSync(join(__dirname, "../../../../packages/i18n/messages/en.json"), "utf8"));
const at = (path: string): unknown =>
  path.split(".").reduce<unknown>((o, key) => (o as Record<string, unknown> | undefined)?.[key], texts);

const feature = (id: string, on: boolean): InstanceFeature => ({
  id,
  group: "web",
  on,
  fixed: null,
  sensitive: false,
  experimental: false,
  section: "instance",
});

describe("what can be turned on or off", () => {
  it("every feature of the contract is in a part of the list, with its words and its section", () => {
    for (const f of contract.features) {
      expect(FEATURE_GROUPS, f.id).toContain(f.group);
      expect(at(wordsOf(f.id).name), f.id).toBe(f.name);
      expect(at(wordsOf(f.id).about), f.id).toBeTypeOf("string");
      expect(
        settingsTabs.some((tab) => tab.id === f.section && tab.panel === "admin"),
        `${f.id}: ${f.section}`,
      ).toBe(true);
    }
  });

  it("can be hidden when it has a screen in somebody's own menus, and only then", () => {
    const here = new Set(
      [...settingsTabs.filter((tab) => tab.panel === "account"), ...menuItems].flatMap(
        (x) => x.offered ?? [],
      ),
    );
    // Only the menu of the phone app has a screen for it.
    here.add("interpreter");
    expect(
      contract.features
        .filter((f) => "menus" in f)
        .map((f) => f.id)
        .sort(),
    ).toEqual([...here].sort());
  });

  it("is found by the words of its name or of its description, on or off", () => {
    const all = [feature("browser", true), feature("web_search", false)];
    const words = (id: string) =>
      id === "browser" ? { name: "Navigateur", about: "Lit des pages" } : { name: "Recherche", about: "Clé" };
    const ids = (typed: string, filter: "all" | "on" | "off") =>
      shownFeatures(all, words, typed, filter).map((f) => f.id);
    expect(ids("", "all")).toEqual(["browser", "web_search"]);
    expect(ids("cle", "all")).toEqual(["web_search"]);
    expect(ids("pages navigateur", "all")).toEqual(["browser"]);
    expect(ids("", "on")).toEqual(["browser"]);
    expect(ids("pages", "off")).toEqual([]);
  });
});
