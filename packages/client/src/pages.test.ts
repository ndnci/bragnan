import { expect, test } from "vitest";
import contract from "../../../contracts/page-tiles.json";
import { parseMarkdown } from "./markdown";
import { addable, firstWords, piecesOf, leastOf, pagesWith, STARTS, startTiles, TILE_KINDS } from "./pages";

test("the kinds and the starts are those of the server", () => {
  expect(TILE_KINDS).toEqual(contract.tiles.map((t) => t.id));
  expect(STARTS).toEqual(contract.starts.map((s) => s.id));
  expect(leastOf("table")).toEqual([4, 3]);
  expect(leastOf("of a later version")).toEqual([1, 1]);
  expect(startTiles("blank")).toEqual([]);
  expect(startTiles("day").map((t) => t.kind)).toContain("agenda");
});

test("what one page needs once is offered once", () => {
  expect(addable([])).toContain("agenda");
  expect(addable([{ kind: "agenda" }, { kind: "note" }])).not.toContain("agenda");
  expect(addable([{ kind: "note" }])).toContain("note");
  expect(addable([])).not.toContain("answer");
});

test("the first words are read without what draws them", () => {
  expect(firstWords("## Budget\n\n- **Rent**: [900](https://a.example)\n```chart\n{}\n```\nDone")).toBe(
    "Budget Rent : 900 Done",
  );
  expect(firstWords("one two three", 7)).toBe("one two…");
});

test("a page is found by its name or by what is on it", () => {
  const pages = [
    { name: "Home", tiles: [{ title: "Rent of the flat" }] },
    { name: "Work", tiles: [{ title: null }] },
  ];
  expect(pagesWith(pages, "rent FLAT").map((p) => p.name)).toEqual(["Home"]);
  expect(pagesWith(pages, " ")).toHaveLength(2);
});

test("a view of an answer is pinned alone, and still read as the same view", () => {
  const chart = '```view:table\n{"title":"Costs","columns":[{"label":"What"}],"rows":[["Rent"]]}\n```';
  const [piece, ...others] = piecesOf(`Here:\n\n${chart}\n\nAnd \`code\`:\n\n\`\`\`js\n1\n\`\`\``);
  expect(others).toEqual([]);
  expect(piece?.title).toBe("Costs");
  expect(parseMarkdown(piece!.text)).toEqual(parseMarkdown(chart));
});
