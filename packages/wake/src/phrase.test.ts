// cspell:ignore Écoute окей Брагнан
import { describe, expect, it } from "vitest";
import { keywordsOf, LEVELS, phraseProblem, SENSITIVITIES, soundsOf, USUAL_PHRASE } from "./phrase";

const HEARD = "OW1 K EY1 B R AE1 G N AH0 N";

describe("the phrase", () => {
  it("is refused when everyday words would wake it, or when it cannot be said in one go", () => {
    expect(phraseProblem(USUAL_PHRASE)).toBeNull();
    expect(phraseProblem("Écoute-moi, l'ami !")).toBeNull();
    expect(phraseProblem("окей Брагнан")).toBeNull();
    expect(phraseProblem("  hé ! ")).toBe("short");
    expect(phraseProblem("a".repeat(41))).toBe("long");
    expect(phraseProblem("ok <b>bragnan")).toBe("characters");
  });

  it("never gives an order to the engine through its sounds", () => {
    expect(soundsOf(` ${HEARD} `)).toHaveLength(10);
    for (const line of ["OW1 K EY1", "OW1 K EY1 :9", "OW1 K EY1 #0", "OW1 K EY1 @X", "OW1 K EY1 a/b", ""])
      expect(soundsOf(line), line).toBeNull();
    expect(keywordsOf([HEARD, "OW1 K EY1 @X"], "normal")).toBe(`${HEARD} :1.5 #0.15 @L0`);
  });

  it("wakes more easily from one level to the next", () => {
    const levels = SENSITIVITIES.map((s) => LEVELS[s]);
    for (const [i, level] of levels.slice(1).entries()) {
      expect(level.threshold).toBeLessThan(levels[i]!.threshold);
      expect(level.boost).toBeGreaterThan(levels[i]!.boost);
    }
  });
});
