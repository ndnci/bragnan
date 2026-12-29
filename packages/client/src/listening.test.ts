import { describe, expect, it } from "vitest";
import { Listener } from "./listening";

/** Listens to one level every 100 ms, and says after how long it stopped. */
function run(levels: (ms: number) => number | null, pauses: boolean, most = 400_000) {
  const l = new Listener(0, pauses);
  for (let ms = 100; ms <= most; ms += 100) if (l.over(levels(ms), ms)) return { ms, heard: l.heard };
  return null;
}

describe("a recording that ends by itself", () => {
  it("ends after a pause in a conversation, once something was said", () => {
    const end = run((ms) => (ms <= 2000 ? 0.1 : 0), true);
    expect(end).toEqual({ ms: 3600, heard: true });
  });
  it("gives up in a conversation where nobody speaks", () => {
    expect(run(() => 0.01, true)).toEqual({ ms: 8100, heard: false });
  });
  it("waits through any silence otherwise, up to its longest", () => {
    expect(run((ms) => (ms <= 2000 ? 0.1 : 0), false, 60_000)).toBeNull();
    expect(run(() => 0.1, false)?.ms).toBe(300_100);
  });
  it("does not take a level it cannot read for a silence", () => {
    const l = new Listener(0, true);
    for (let ms = 100; ms <= 20_000; ms += 100) expect(l.over(null, ms)).toBe(false);
    expect(l.unmeasured).toBe(true);
    // Measured again: it waits for a first word from there.
    expect(l.over(0, 27_900)).toBe(false);
    expect(l.over(0, 28_100)).toBe(true);
  });
  it("ends at its longest even when no level is read", () => {
    expect(run(() => null, true)?.ms).toBe(300_100);
  });
});
