// Names in another language are sorted and found here. cspell:ignore Éclair fbills fzoo
import { describe, expect, it } from "vitest";
import type { FileEntry, Folder } from "@/lib/api";
import {
  LOOK,
  NOTHING,
  insideOne,
  itemsOf,
  lookFrom,
  nameEnd,
  only,
  shown,
  stepTo,
  stillThere,
  toggled,
  typed,
  upTo,
} from "./logic";

const file = (name: string, more: Partial<FileEntry> = {}) =>
  ({ id: name, name, size: 1, updated_at: "2027-01-01T00:00:00Z", favorite: false, ...more }) as FileEntry;
const folder = (name: string, more: Partial<Folder> = {}) =>
  ({ id: name, name, items: 0, updated_at: "2027-01-01T00:00:00Z", favorite: false, ...more }) as Folder;
const names = (items: { name: string }[]) => items.map((i) => i.name);

describe("what is shown", () => {
  const items = itemsOf(
    [folder("Zoo"), folder("Art")],
    [
      file("photo 10.png", { size: 5 }),
      file("Photo 2.png", { size: 9 }),
      file(".env"),
      file("bill.pdf", { size: 7 }),
    ],
  );

  it("is in the order of a person: folders first, 2 before 10", () => {
    expect(names(shown(items, LOOK, "en"))).toEqual([
      "Art",
      "Zoo",
      ".env",
      "bill.pdf",
      "Photo 2.png",
      "photo 10.png",
    ]);
    expect(names(shown(items, { sort: "name", down: true, hidden: false }, "en"))).toEqual([
      "Zoo",
      "Art",
      "photo 10.png",
      "Photo 2.png",
      "bill.pdf",
    ]);
    expect(names(shown(items, { sort: "size", down: true, hidden: false }, "en"))).toEqual([
      "Art",
      "Zoo",
      "Photo 2.png",
      "bill.pdf",
      "photo 10.png",
    ]);
  });

  it("follows what was kept on this device, whatever is written there", () => {
    expect(lookFrom(null)).toEqual(LOOK);
    expect(lookFrom({ view: "details", sort: "color", hidden: false, folded: ["tree", 3] })).toEqual({
      ...LOOK,
      view: "details",
      hidden: false,
      folded: ["tree"],
    });
  });
});

describe("what is chosen", () => {
  const order = ["a", "b", "c", "d", "e"];

  it("is one, some of them, or all from one to another", () => {
    const some = toggled(toggled(only("a"), "c"), "a");
    expect([...some.keys]).toEqual(["c"]);
    const range = upTo(only("d"), "b", order);
    expect([...range.keys]).toEqual(["b", "c", "d"]);
    // From the same place again, not from the last one.
    expect([...upTo(range, "e", order).keys]).toEqual(["d", "e"]);
    expect([...upTo(NOTHING, "c", order).keys]).toEqual(["c"]);
  });

  it("forgets what is gone", () => {
    const c = upTo(only("a"), "c", order);
    expect([...stillThere(c, ["a", "b"]).keys]).toEqual(["a", "b"]);
    expect(stillThere(c, order)).toBe(c);
  });

  it("follows the arrows, in lines of three", () => {
    expect(stepTo(order, undefined, "ArrowDown", 3)).toBe("a");
    expect(stepTo(order, "a", "ArrowDown", 3)).toBe("d");
    expect(stepTo(order, "c", "ArrowDown", 3)).toBe("e");
    expect(stepTo(order, "e", "ArrowDown", 3)).toBe("e");
    expect(stepTo(order, "b", "ArrowUp", 3)).toBe("b");
    expect(stepTo(order, "c", "Home", 3)).toBe("a");
    expect(stepTo(order, "c", "End", 3)).toBe("e");
    expect(stepTo([], undefined, "End", 3)).toBeUndefined();
  });

  it("goes to the name that is typed", () => {
    const items = itemsOf([], [file("Bank"), file("bills"), file("Éclair"), file("zoo")]);
    expect(typed(items, undefined, "b", "fr")).toBe("fBank");
    expect(typed(items, "fBank", "b", "fr")).toBe("fbills");
    expect(typed(items, "fbills", "bi", "fr")).toBe("fbills");
    expect(typed(items, "fbills", "e", "fr")).toBe("fÉclair");
    expect(typed(items, "fzoo", "x", "fr")).toBeUndefined();
  });
});

it("never puts a folder into itself", () => {
  const tree = [
    { id: "a", parent_id: null },
    { id: "b", parent_id: "a" },
    { id: "c", parent_id: "b" },
  ];
  expect(insideOne("c", new Set(["a"]), tree)).toBe(true);
  expect(insideOne("a", new Set(["b"]), tree)).toBe(false);
  expect(insideOne(undefined, new Set(["b"]), tree)).toBe(false);
});

it("chooses the name without its ending", () => {
  expect(nameEnd("report.final.pdf", false)).toBe(12);
  expect(nameEnd(".env", false)).toBe(4);
  expect(nameEnd("v1.2", true)).toBe(4);
});
