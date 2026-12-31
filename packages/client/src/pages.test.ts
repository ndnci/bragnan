import { expect, test } from "vitest";
import contract from "../../../contracts/page-tiles.json";
import { parseMarkdown } from "./markdown";
import {
  addable,
  clockOf,
  daysTo,
  degrees,
  careOf,
  firstWords,
  forVisitors,
  leastOf,
  pagesWith,
  piecesOf,
  siteAddress,
  skyOf,
  STARTS,
  startTiles,
  TILE_KINDS,
  windIn,
} from "./pages";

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

test("counts days across a change of hour and of year", () => {
  expect(daysTo("2027-01-01", "2026-12-30")).toBe(2);
  expect(daysTo("2027-03-29", "2027-03-27")).toBe(2);
  expect(daysTo("2026-12-30", "2026-12-30")).toBe(0);
  expect(daysTo("2026-12-25", "2026-12-30")).toBe(-5);
});

test("completes the address of a site, and refuses what is not one", () => {
  expect(siteAddress(" example.com/a ")).toBe("https://example.com/a");
  expect(siteAddress("http://localhost:3000")).toBe("http://localhost:3000/");
  for (const wrong of [
    "",
    "two words",
    "word",
    "javascript:alert(1)",
    "ftp://example.com",
    "https://me:pass@example.com",
  ])
    expect(siteAddress(wrong), wrong).toBeNull();
});

test("has a sky for every code of the weather, and says it in the unit of the person", () => {
  expect([0, 2, 3, 45, 53, 63, 75, 81, 86, 95].map((c) => skyOf(c))).toEqual([
    "clear",
    "fewClouds",
    "clouds",
    "fog",
    "drizzle",
    "rain",
    "snow",
    "showers",
    "snow",
    "storm",
  ]);
  expect(skyOf(null)).toBeNull();
  expect([degrees(20), degrees(20, "fahrenheit"), degrees(-0.4)]).toEqual([20, 68, 0]);
  expect([windIn(16.1), windIn(16.1, "fahrenheit")]).toEqual([16, 10]);
});

test("writes what is left of a timer", () => {
  expect([clockOf(1499.2), clockOf(3909), clockOf(0), clockOf(-3)]).toEqual([
    "25:00",
    "1:05:09",
    "0:00",
    "0:00",
  ]);
});

test("keeps what somebody has, and what acts, away from visitors", () => {
  const tiles = ["note", "mail", "tasks", "bank", "health", "ask", "table", "weather"].map((kind) => ({
    kind,
  }));
  const { seen, kept } = forVisitors(tiles);
  expect(seen.map((t) => t.kind)).toEqual(["note", "table", "weather"]);
  expect(kept.map((t) => t.kind)).toEqual(["mail", "tasks", "bank", "health", "ask"]);
});

test("counts the checks that need care, and says when one cannot wait", () => {
  const checks = (...said: string[]) => said.map((status) => ({ status }));
  expect(careOf(checks("ok", "off", "accepted", "unknown"))).toEqual({ count: 0, critical: false });
  expect(careOf(checks("ok", "warning", "critical"))).toEqual({ count: 2, critical: true });
});
