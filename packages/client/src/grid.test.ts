import { describe, expect, test } from "vitest";
import { COLUMNS, inOrder, moved, reordered, resized, samePlaces, stepped, type Place } from "./grid";

const at = (id: string, x: number, y: number, w: number, h: number): Place => ({ id, x, y, w, h });
const place = (tiles: Place[], id: string) => {
  const { x, y, w, h } = tiles.find((t) => t.id === id)!;
  return [x, y, w, h];
};
const sound = (tiles: Place[]) =>
  tiles.every(
    (a, i) =>
      a.x >= 0 &&
      a.y >= 0 &&
      a.x + a.w <= COLUMNS &&
      tiles
        .slice(i + 1)
        .every((b) => a.x >= b.x + b.w || b.x >= a.x + a.w || a.y >= b.y + b.h || b.y >= a.y + a.h),
  );

const page = [at("a", 0, 0, 6, 4), at("b", 6, 0, 6, 4), at("c", 0, 4, 12, 3)];

describe("the tiles of a page", () => {
  test("one put on another sends it below, and what is under follows", () => {
    const now = moved(page, "b", 0, 0);
    expect(place(now, "b")).toEqual([0, 0, 6, 4]);
    expect(place(now, "a")).toEqual([0, 4, 6, 4]);
    expect(place(now, "c")).toEqual([0, 8, 12, 3]);
    expect(place(page, "a"), "what was given stays").toEqual([0, 0, 6, 4]);
  });

  test("one brought down past the middle of another takes its place", () => {
    expect(place(moved(page, "a", 0, 1), "a"), "not far enough").toEqual([0, 0, 6, 4]);
    const now = moved(page, "a", 0, 5);
    expect(place(now, "c")[1]).toBe(4);
    expect(place(now, "a")).toEqual([0, 7, 6, 4]);
  });

  test("a tall one put on the top of a small one goes before it, whatever their heights", () => {
    const two = [at("small", 0, 0, 4, 2), at("tall", 4, 0, 4, 8)];
    const now = moved(two, "tall", 0, 0);
    expect(place(now, "tall")).toEqual([0, 0, 4, 8]);
    expect(place(now, "small")).toEqual([0, 8, 4, 2]);
    // Its lower edge is what goes past the one under it: no need to bring it down by its whole height.
    const one = [at("tall", 0, 0, 4, 8), at("small", 0, 8, 4, 2)];
    expect(place(moved(one, "tall", 0, 2), "small")).toEqual([0, 0, 4, 2]);
  });

  test("nothing leaves the page, and nothing floats", () => {
    expect(place(moved(page, "a", 40, 90), "a")).toEqual([6, 7, 6, 4]);
    expect(place(moved(page, "a", -4, -9), "a")).toEqual([0, 0, 6, 4]);
  });

  test("one made larger stops at the edge and pushes; made smaller, never under what it needs", () => {
    const now = resized(page, "a", 20, 6);
    expect(place(now, "a")).toEqual([0, 0, 12, 6]);
    expect(sound(now)).toBe(true);
    expect(place(resized(page, "a", 1, 1, [3, 2]), "a")).toEqual([0, 0, 3, 2]);
  });

  test("the keyboard goes past a neighbour in one step, and stops at the edges", () => {
    expect(place(stepped(page, "c", "up"), "c")).toEqual([0, 0, 12, 3]);
    expect(place(stepped(page, "a", "right"), "a")[0]).toBe(1);
    expect(samePlaces(stepped(page, "a", "up"), page)).toBe(true);
    expect(samePlaces(stepped(page, "a", "left"), page)).toBe(true);
    expect(samePlaces(stepped(page, "c", "down"), page)).toBe(true);
  });

  test("on a phone, one goes before or after its neighbour, whatever their sizes", () => {
    const ids = (tiles: Place[]) => inOrder(tiles).map((t) => t.id);
    expect(ids(reordered(page, "b", -1))).toEqual(["b", "a", "c"]);
    expect(ids(reordered(page, "b", 1))).toEqual(["a", "c", "b"]);
    expect(samePlaces(reordered(page, "a", -1), page)).toBe(true);
    const odd = [at("a", 0, 0, 3, 8), at("b", 3, 0, 9, 2), at("c", 3, 2, 4, 5), at("d", 7, 2, 5, 3)];
    for (const { id } of odd)
      for (const by of [-1, 1] as const) {
        const order = ids(odd);
        const i = order.indexOf(id);
        const now = reordered(odd, id, by);
        expect(sound(now)).toBe(true);
        if (order[i + by]) expect(ids(now).indexOf(id)).toBe(i + by);
      }
  });

  test("whatever is done, nothing covers anything", () => {
    let tiles = [...page, at("d", 0, 7, 4, 2), at("e", 4, 7, 5, 6), at("f", 9, 7, 3, 3)];
    // The same moves each time: a failure can be looked at.
    let seed = 7;
    const some = (n: number) => (seed = (seed * 1103515245 + 12345) % 2147483648) % n;
    for (let i = 0; i < 400; i++) {
      const id = tiles[some(tiles.length)]!.id;
      tiles =
        some(2) === 0
          ? moved(tiles, id, some(14) - 1, some(24))
          : resized(tiles, id, some(12) + 1, some(9) + 1, [2, 2]);
      expect(sound(tiles), `move ${i}`).toBe(true);
    }
  });
});
