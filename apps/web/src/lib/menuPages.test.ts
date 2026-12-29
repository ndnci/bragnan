import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import contract from "../../../../contracts/features.json";
import { hides, menuFor, offers } from "./access";
import { ADMINISTRATION } from "./capabilities";
import { faceOf, menuOf, menuPages, pageOf } from "./menuPages";
import { settingsTabs } from "./settingsTabs";

const texts = JSON.parse(readFileSync(join(__dirname, "../../../../packages/i18n/messages/en.json"), "utf8"))
  .settings as Record<"tabs" | "pages" | "groups", Record<string, string>>;

const everything = contract.features.map((f) => f.id);
const owner = (features: string[], hidden_features: string[] = []) => ({
  role: { capabilities: [...ADMINISTRATION] },
  hosting_subscription: false,
  features,
  user: { preferences: { hidden_features } },
});
const ids = (menu: { id: string }[]) => menu.map((e) => e.id);

describe("the menus of My Bragnan and Administration", () => {
  it("have every section once, in an entry of its own space", () => {
    const placed = menuPages.flatMap((p) => p.sections);
    expect([...placed].sort()).toEqual(settingsTabs.map((t) => t.id).sort());
    for (const { id, panel } of settingsTabs) expect(pageOf(id)?.panel, id).toBe(panel);
    expect(new Set(ids([...menuPages])).size).toBe(menuPages.length);
  });

  it("keep the entries of a group together, with a name for each", () => {
    for (const panel of ["account", "admin"] as const) {
      const groups = menuPages.filter((p) => p.panel === panel).map((p) => p.group);
      expect(groups.filter((g, i) => g !== groups[i - 1]).length, panel).toBe(new Set(groups).size);
      for (const g of groups) expect(texts.groups[g], g).toBeTypeOf("string");
    }
    for (const p of menuPages)
      if (p.sections.length > 1) {
        expect(texts.pages[p.id], p.id).toBeTypeOf("string");
        expect(p.icon, p.id).toBeDefined();
        // The way back and the page would have the same name one after the other.
        for (const s of p.sections) expect(texts.tabs[s], `${p.id}: ${s}`).not.toBe(texts.pages[p.id]);
      }
  });

  it("call an entry by its only page when the others are not there", () => {
    const training = settingsTabs.filter((t) => t.id === "workshop" || t.id === "training");
    expect(faceOf(menuOf("account", training)[0]!).label).toBe("pages.workshop");
    expect(faceOf(menuOf("account", training.slice(0, 1))[0]!).label).toBe("tabs.workshop");
  });

  it("leave out what is off, and what the person hid, from their own menu only", () => {
    expect(ids(menuFor(owner([]), "account"))).not.toContain("computers");
    expect(ids(menuFor(owner(["computers"]), "account"))).toContain("computers");
    const hidden = owner(everything, ["computers", "github"]);
    expect(ids(menuFor(hidden, "account"))).not.toContain("computers");
    // Hidden, it still opens from a link; and Administration keeps what it sets for everyone.
    expect(hides(hidden, "computers") && offers(hidden, "computers")).toBe(true);
    expect(menuFor(hidden, "admin").flatMap((e) => e.tabs.map((t) => t.id))).toContain("githubApp");
  });

  it("name features that exist", () => {
    for (const { id, offered } of settingsTabs) if (offered) expect(everything, id).toContain(offered);
  });
});
