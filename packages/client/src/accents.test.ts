import { describe, expect, it } from "vitest";
import { ACCENTS, accentOf, accentOn, tintOf } from "./accents";

const luminance = (hex: string) => {
  const [r, g, b] = [1, 3, 5]
    .map((at) => parseInt(hex.slice(at, at + 2), 16) / 255)
    .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
};
const contrast = (a: string, b: string) => {
  const [high, low] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (high! + 0.05) / (low! + 0.05);
};

/** The grounds of the app (apps/web/src/app/globals.css). */
const GROUNDS = {
  light: ["#f4f3f9", "#ffffff", "#eeedf6"],
  dark: ["#0b0d13", "#141722", "#1b1e2b"],
} as const;

describe("the colours of the interface", () => {
  it("are ten, each with its ten shades, none twice", () => {
    expect(ACCENTS).toHaveLength(10);
    for (const a of ACCENTS) expect(a.shades, a.id).toHaveLength(10);
    const all = ACCENTS.flatMap((a) => a.shades);
    expect(new Set(all).size).toBe(all.length);
  });

  it("are read on every ground of the app, and carry words themselves", () => {
    for (const a of ACCENTS) {
      for (const theme of ["light", "dark"] as const)
        for (const ground of GROUNDS[theme])
          expect(contrast(accentOn(a, theme), ground), `${a.id} on ${ground}`).toBeGreaterThanOrEqual(4.5);
      // A full button: white on the seventh shade by day and on the ninth at night, as Mantine fills them.
      for (const shade of [6, 8])
        expect(contrast("#ffffff", a.shades[shade]!), `white on ${a.id} ${shade}`).toBeGreaterThanOrEqual(
          4.5,
        );
      // The button of the phone, by night: dark words on the pale shade.
      expect(contrast("#0b0d13", accentOn(a, "dark")), a.id).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("follow the instance until the person chooses", () => {
    expect(accentOf(undefined, undefined).id).toBe("violet");
    expect(accentOf("instance", "teal").id).toBe("teal");
    expect(accentOf("pink", "teal").id).toBe("pink");
    expect(accentOf("one of tomorrow", "teal").id).toBe("violet");
    expect(tintOf(accentOf("violet"))).toBeNull();
    expect(tintOf(accentOf("blue"))?.hue).toBe(258);
  });
});
