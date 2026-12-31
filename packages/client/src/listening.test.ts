import { afterEach, describe, expect, it, vi } from "vitest";
import { Cutter, Listener, Pieces, Preview } from "./listening";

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

/** When the pieces of a recording end, listening to one level every 100 ms. */
function cuts(levels: (ms: number) => number | null, until: number) {
  const c = new Cutter(0);
  const at: { ms: number; sound: boolean }[] = [];
  for (let ms = 100; ms <= until; ms += 100)
    if (c.over(levels(ms), ms)) {
      at.push({ ms, sound: c.sound });
      c.restart(ms);
    }
  return at;
}

describe("a long recording is cut", () => {
  it("never when it is short", () => {
    expect(cuts((ms) => (ms % 2000 < 600 ? 0 : 0.1), 14_000)).toEqual([]);
  });
  it("in a pause, once it is long enough", () => {
    // Somebody breathes for 600 ms every 4 s.
    const [first] = cuts((ms) => (ms % 4000 < 600 ? 0 : 0.1), 20_000);
    expect(first).toEqual({ ms: 16_300, sound: true });
  });
  it("in a shorter silence when no pause comes", () => {
    const [first] = cuts((ms) => (ms % 5000 < 300 ? 0 : 0.1), 30_000);
    expect(first).toEqual({ ms: 25_100, sound: true });
  });
  it("wherever it is before it is too long, even when nothing is measured", () => {
    expect(cuts(() => 0.1, 60_000).map((c) => c.ms)).toEqual([28_000, 56_000]);
    expect(cuts(() => null, 30_000)).toEqual([{ ms: 28_000, sound: true }]);
  });
  it("and a piece where nobody spoke says so", () => {
    expect(cuts(() => 0, 16_000)).toEqual([{ ms: 15_000, sound: false }]);
  });
});

describe("the pieces of a recording", () => {
  const later = () => new Promise((r) => setTimeout(r, 1));

  it("are written down in order, one at a time", async () => {
    let [now, most] = [0, 0];
    const seen: string[] = [];
    const p = new Pieces<string>(
      async (s) => {
        most = Math.max(most, ++now);
        await later();
        now--;
        return s;
      },
      (w) => seen.push(w),
      "Please",
    );
    for (const s of ["buy bread", "and milk", "tonight."]) p.add(s);
    expect(await p.words()).toBe("Please buy bread and milk tonight.");
    expect(most).toBe(1);
    expect(seen).toEqual([
      "Please buy bread",
      "Please buy bread and milk",
      "Please buy bread and milk tonight.",
    ]);
  });

  it("are kept when the server does not answer, and go on from the one that failed", async () => {
    let down = false;
    const asked: string[] = [];
    const p = new Pieces<string>(
      async (s) => {
        asked.push(s);
        await later();
        if (down) throw new Error("down");
        return s;
      },
      undefined,
      undefined,
      undefined,
      undefined,
      0,
    );
    p.add("one");
    await p.words();
    down = true;
    p.add("two");
    p.add("three");
    await expect(p.words()).rejects.toThrow("down");
    expect([p.known, p.left]).toEqual(["one", ["two", "three"]]);
    // Nothing tries again by itself.
    const tries = asked.length;
    await later();
    await later();
    expect(asked.length).toBe(tries);
    down = false;
    expect(await p.words()).toBe("one two three");
    expect(asked.filter((s) => s === "one")).toHaveLength(1);
    expect(p.left).toEqual([]);
  });

  it("are tried again by themselves in smaller parts, once", async () => {
    const asked: string[] = [];
    const left: string[][] = [];
    let longest = 8;
    const p = new Pieces<string>(
      async (s) => {
        asked.push(s);
        if (s.length > longest) throw new Error("too long");
        return s;
      },
      (_, waiting) => left.push([...waiting]),
      "",
      [],
      async (s) => s.split(" "),
      0,
    );
    p.add("bread");
    p.add("and some milk");
    expect(await p.words()).toBe("bread and some milk");
    expect(asked).toEqual(["bread", "and some milk", "and", "some", "milk"]);
    // What is kept meanwhile is the parts that still wait.
    expect(left).toEqual([["and some milk"], ["some", "milk"], ["milk"], []]);

    // Parts that fail too are not cut without end.
    longest = 0;
    asked.length = 0;
    p.add("for tonight");
    await expect(p.words()).rejects.toThrow("too long");
    expect(p.left).toEqual(["for", "tonight"]);
    expect(asked.length).toBeLessThanOrEqual(3);
  });

  it("go on in another page from what was kept", async () => {
    const left: number[] = [];
    const p = new Pieces<string>(
      async (s) => s,
      (_, waiting) => left.push(waiting.length),
      "one",
      ["two", "three"],
    );
    expect(await p.words()).toBe("one two three");
    expect(left).toEqual([1, 0]);
  });

  it("have no words when there is no piece", async () => {
    expect(await new Pieces<string>(async (s) => s).words()).toBe("");
  });
});

describe("the words shown while somebody speaks", () => {
  afterEach(() => void vi.useRealTimers());

  /** A server that takes this long for each look, or fails. */
  const looks = (took: number, fails: (n: number) => Error | null = () => null) => {
    vi.useFakeTimers();
    const [asked, shown]: [number[], string[]] = [[], []];
    let heard = 0;
    const preview = new Preview<number>(
      () => ++heard,
      async (n) => {
        asked.push(Date.now());
        await new Promise((go) => setTimeout(go, took));
        const e = fails(asked.length);
        if (e) throw e;
        return `words ${n}`;
      },
      (words) => shown.push(words),
      (e) => (e as Error).message === "busy",
    );
    return { preview, asked, shown };
  };

  it("asks for them one at a time, and stops when it is told to", async () => {
    const { preview, asked, shown } = looks(500);
    await vi.advanceTimersByTimeAsync(7_600);
    expect(shown).toEqual(["words 1", "words 2", "words 3"]);
    preview.stop();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(asked).toHaveLength(3);
  });

  it("asks less often when it takes longer, and leaves a server that cannot follow alone", async () => {
    const slower = looks(2_000);
    await vi.advanceTimersByTimeAsync(13_000);
    expect(slower.asked).toHaveLength(2);
    const late = looks(4_000);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(late.asked).toHaveLength(1);
    expect(late.shown).toEqual(["words 1"]);
  });

  it("waits a little when the server works for somebody else, and gives up on any other failure", async () => {
    const busy = looks(10, (n) => (n === 1 ? new Error("busy") : null));
    await vi.advanceTimersByTimeAsync(7_500);
    expect(busy.shown).toEqual(["words 2"]);
    busy.preview.stop();
    const broken = looks(10, () => new Error("broken"));
    await vi.advanceTimersByTimeAsync(60_000);
    expect(broken.asked).toHaveLength(1);
  });
});
