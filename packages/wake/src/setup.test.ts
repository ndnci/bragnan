import { describe, expect, it } from "vitest";
import { MAX_LINES } from "./phrase";
import { advance, START, type Heard, type Setup } from "./setup";

const line = (last: string) => `OW1 K EY1 B R AE1 G N AH0 ${last}`;
const said = (sounds: string, spotted = false): Heard => ({ kind: "said", sounds, spotted });
const after = (from: Setup, ...what: Heard[]) => what.reduce(advance, from);
const learned = after(START, said(line("N")), said(line("M")), said(line("N")));
const proved = after(learned, said(line("N"), true), said(line("N"), true), said(line("N"), true));

describe("choosing the phrase", () => {
  it("learns each way of saying it once", () => {
    expect(learned).toMatchObject({ step: "try", lines: [line("N"), line("M")], count: 0 });
  });

  it("does not count what is too short to look for", () => {
    expect(after(START, said("OW1 K"), said(""))).toMatchObject({ step: "learn", count: 0, note: "unclear" });
  });

  it("wants it heard three times in a row, and learns what it missed", () => {
    const missed = after(learned, said(line("N"), true), said(line("N"), true), said(line("NG")));
    expect(missed).toMatchObject({ step: "try", count: 0, note: "missed" });
    expect(missed.lines).toContain(line("NG"));
    expect(after(missed, said(line("N"), true), said(line("N"), true)).step).toBe("try");
    expect(proved.step).toBe("other");
  });

  it("advises another phrase after too many misses, and keeps few lines", () => {
    const misses = Array.from({ length: 12 }, (_, i) => said(line(`X${i}`)));
    const hard = after(learned, ...misses);
    expect(hard.note).toBe("hard");
    expect(hard.lines).toHaveLength(MAX_LINES);
    expect(hard.lines.at(-1)).toBe(line("X11"));
  });

  it("ends only when something else was said, and nothing of it was taken for the phrase", () => {
    expect(after(proved, { kind: "over" })).toMatchObject({ step: "other", note: "silent" });
    expect(after(proved, said("AH0 B"), { kind: "over" }).step).toBe("done");
  });

  it("gives up the line that something else sounds like, and proves the others again", () => {
    const confused = after(proved, { kind: "spotted", line: 0 });
    expect(confused).toMatchObject({ step: "try", lines: [line("M")], count: 0, note: "confused" });
    const one = { ...proved, lines: [line("N")] };
    expect(after(one, { kind: "spotted", line: 0 })).toMatchObject({ step: "learn", lines: [] });
  });
});
