import { expect, it } from "vitest";
import type { Release } from "./api";
import { isBefore, readOnTheWay, waitsForSomeone } from "./updates";

const list = (...versions: string[]) =>
  versions.map((v) => ({ version: v.replace("!", ""), breaking: v.endsWith("!") }) as Release);

it("a version says which ones before it have changes to read", () => {
  const newer = list("0.21.0", "0.20.0!", "0.19.0", "0.18.0!", "0.17.0");
  const past = (i: number) => readOnTheWay(newer, newer[i]!);
  expect(past(0)).toEqual(["0.20.0", "0.18.0"]);
  // Its own changes are said apart.
  expect(past(1)).toEqual(["0.18.0"]);
  expect(past(3)).toEqual([]);
  expect(past(4)).toEqual([]);
});

it("a version comes before another one", () => {
  for (const [a, b] of [
    ["0.27.0", "0.28.0"],
    ["0.9.0", "0.10.0"],
    ["0.28.0-beta.2", "0.28.0"],
    ["0.28.0-beta.2", "0.28.0-beta.10"],
  ] as const) {
    expect(isBefore(a, b), `${a} ${b}`).toBe(true);
    expect(isBefore(b, a), `${b} ${a}`).toBe(false);
  }
  expect(isBefore("0.28.0", "0.28.0")).toBe(false);
  // A build of one's own says nothing of what came before.
  expect(isBefore("latest", "0.28.0")).toBe(false);
});

it("the first one to read holds back what installs itself", () => {
  expect(waitsForSomeone(list("0.21.0", "0.20.0!", "0.19.0", "0.18.0!", "0.17.0"))).toBe("0.18.0");
  expect(waitsForSomeone(list("0.21.0"))).toBeUndefined();
});
