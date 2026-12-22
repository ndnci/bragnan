import { readFileSync } from "node:fs";
import { beforeEach, describe, expect, it } from "vitest";
import { controls, findPlace, tour, useGuide } from "./guide";
import { menuItems } from "./menu";
import { settingsTabs } from "./settingsTabs";
import { useUi } from "./store";

const en = JSON.parse(readFileSync("../../packages/i18n/messages/en.json", "utf8")) as object;
const message = (path: string) =>
  path.split(".").reduce<unknown>((v, k) => (v as Record<string, unknown> | undefined)?.[k], en);

describe("places", () => {
  it("has a name for every one, and knows nothing else", () => {
    const ids = [
      ...Object.keys(controls),
      ...menuItems.map((m) => `menu.${m.id}`),
      ...settingsTabs.map((s) => `section.${s.id}`),
    ];
    for (const id of ids) expect(typeof message(findPlace(id)!.label), id).toBe("string");
    for (const id of ["menu.nowhere", "section.", "constructor", "#password", ""])
      expect(findPlace(id), id).toBeNull();
  });

  it("has words for every step of the tour", () => {
    for (const s of tour) {
      expect(typeof message(`guide.tour.${s.words}.title`)).toBe("string");
      expect(typeof message(`guide.tour.${s.words}.body`)).toBe("string");
      expect(findPlace(s.place), s.place).not.toBeNull();
    }
  });
});

describe("following a guide", () => {
  beforeEach(() => {
    useGuide.getState().stop();
    useUi.getState().closePanel();
    useUi.getState().setMenuOpen(false);
  });

  it("opens the place of each step, and leaves the screen there at the end", () => {
    const { start, go } = useGuide.getState();
    start([
      { place: "menu.account", text: "Open My Bragnan." },
      { place: "section.models", text: "Your models." },
      { place: "section.updates", text: "New versions." },
      { place: "composer", text: "Ask me." },
    ]);
    expect(useUi.getState()).toMatchObject({ menuOpen: true, panel: null });
    go(1);
    expect(useUi.getState()).toMatchObject({
      menuOpen: false,
      route: { panel: "account", section: "models" },
    });
    go(2);
    expect(useUi.getState()).toMatchObject({ route: { panel: "admin", section: "updates" } });
    go(3);
    expect(useUi.getState()).toMatchObject({ panel: null, menuOpen: false });
    go(4);
    expect(useGuide.getState().steps).toEqual([]);
  });

  it("leaves out places this app does not have", () => {
    useGuide.getState().start([{ place: "somewhere", text: "?" }]);
    expect(useGuide.getState().steps).toEqual([]);
  });
});
