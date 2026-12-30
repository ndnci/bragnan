import { describe, expect, it } from "vitest";
import contract from "../../../contracts/accents.json";
import { inksOf } from "./hologram/projection";
import { paletteOf, stateColor, type SphereTheme } from "./states";
import { tintedHex, turnOf } from "./tint";

const light = (hex: string) => {
  const [r, g, b] = [1, 3, 5]
    .map((at) => parseInt(hex.slice(at, at + 2), 16) / 255)
    .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
};
const others = contract.accents.slice(1);

describe("the colour of the sphere", () => {
  it("is the violet of the design until another is chosen", () => {
    expect(tintedHex("#9d8cff", null)).toBe("#9d8cff");
    expect(turnOf(null)).toBe(0);
    expect(stateColor("dark", "violet")).toBe("#9d8cff");
    expect(inksOf("light").pane).toBe("rgba(106,77,240,0.12)");
    expect(paletteOf("dark").dotHue).toBe(250);
  });

  it("is as light as the violet in every colour, so that what stands on it is read as well", () => {
    for (const { id, ...tint } of others)
      for (const violet of ["#615a9b", "#17172b", "#b8acf5", "#7a66e8", "#2f2a63"]) {
        const turned = tintedHex(violet, tint);
        expect(turned, id).toMatch(/^#[0-9a-f]{6}$/);
        expect(Math.abs(light(turned) - light(violet)), `${id} ${violet} ${turned}`).toBeLessThan(0.012);
      }
  });

  it("changes with the colour, never what says a state", () => {
    for (const theme of ["dark", "light"] as SphereTheme[]) {
      const seen = new Set(contract.accents.map((a, i) => stateColor(theme, "violet", i ? a : null)));
      expect(seen.size).toBe(contract.accents.length);
      for (const tint of others) expect(stateColor(theme, "red", tint)).toBe(stateColor(theme, "red"));
      const bodies = contract.accents.map((a, i) => JSON.stringify(paletteOf(theme, i ? a : null).base));
      expect(new Set(bodies).size).toBe(bodies.length);
    }
  });
});
