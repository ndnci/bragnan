import { readFileSync } from "node:fs";
import { beforeEach, describe, expect, it } from "vitest";
import { cardPosition, controls, findPlace, holePath, spotlight, tour, useGuide } from "./guide";
import { menuItems } from "./menu";
import { settingsTabs } from "./settingsTabs";
import { useUi } from "./store";

const en = JSON.parse(readFileSync("../../packages/i18n/messages/en.json", "utf8")) as object;
const message = (path: string) =>
  path.split(".").reduce<unknown>((v, k) => (v as Record<string, unknown> | undefined)?.[k], en);

const screen = { width: 1280, height: 800 };
const card = { width: 330, height: 160 };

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

describe("geometry", () => {
  const inside = (p: { left: number; top: number }) =>
    p.left >= 0 && p.top >= 0 && p.left + card.width <= screen.width && p.top + card.height <= screen.height;

  it("keeps the words on screen and off the place", () => {
    const places = [
      { left: 1200, top: 20, width: 40, height: 40 },
      { left: 300, top: 700, width: 680, height: 80 },
      { left: 20, top: 300, width: 180, height: 34 },
      { left: 500, top: 250, width: 300, height: 300 },
    ];
    for (const place of places) {
      const light = spotlight(place, screen);
      const at = cardPosition(light, card, screen);
      expect(inside(at)).toBe(true);
      const apart =
        at.left >= light.left + light.width ||
        at.left + card.width <= light.left ||
        at.top >= light.top + light.height ||
        at.top + card.height <= light.top;
      expect(apart).toBe(true);
    }
    expect(inside(cardPosition({ left: 4, top: 4, width: 1272, height: 792 }, card, screen))).toBe(true);
    expect(inside(cardPosition(null, card, screen))).toBe(true);
  });

  it("cuts a closed hole in the veil", () => {
    const path = holePath({ left: 10, top: 20, width: 100, height: 40 }, screen);
    expect(path.match(/Z/g)).toHaveLength(2);
    expect(path).not.toContain("NaN");
  });
});
