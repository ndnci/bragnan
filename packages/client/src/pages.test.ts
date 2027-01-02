import { describe, expect, it, test } from "vitest";
import contract from "../../../contracts/page-tiles.json";
import currencies from "../../reference/currencies.json";
import { parseMarkdown } from "./markdown";
import {
  addable,
  buttonsReady,
  clockOf,
  converted,
  counted,
  daysTo,
  degrees,
  careOf,
  firstWords,
  RATED,
  forVisitors,
  grouped,
  isSceneFile,
  leastOf,
  linesOf,
  listed,
  pagesWith,
  piecesOf,
  pointsOf,
  pressed,
  siteAddress,
  sizeOf,
  skyOf,
  STARTS,
  startsFor,
  startTiles,
  TILE_GROUPS,
  TILE_KINDS,
  windIn,
  isWhen,
  whenOf,
  type When,
} from "./pages";

test("the kinds and the starts are those of the server", () => {
  expect(TILE_KINDS).toEqual(contract.tiles.map((t) => t.id));
  expect(STARTS).toEqual(contract.starts.map((s) => s.id));
  expect(leastOf("table")).toEqual([4, 3]);
  expect(leastOf("of a later version")).toEqual([1, 1]);
  expect(startTiles("blank")).toEqual([]);
  expect(startTiles("day").map((t) => t.kind)).toContain("agenda");
});

test("a page begins with what the instance has and the person may do", () => {
  const me = (features: string[], capabilities: string[]) => ({ features, role: { capabilities } });
  expect(startsFor(me(["tables"], ["connect"]))).toEqual(STARTS);
  expect(startsFor(me([], ["connect"]))).not.toContain("budget");
  expect(startsFor(me(["tables"], []))).not.toContain("open_source");
  const kinds = (features: string[]) => startTiles("day", me(features, [])).map((t) => t.kind);
  expect(kinds(["weather"])).toContain("weather");
  expect(kinds([])).not.toContain("weather");
});

test("what one page needs once is offered once", () => {
  expect(addable([])).toContain("inbox");
  expect(addable([{ kind: "inbox" }, { kind: "note" }])).not.toContain("inbox");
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

  // The calendar of who looks is nobody's on the web: only what the timeline has beside it is seen.
  const calendar = { kind: "timeline", config: { calendar: true } };
  const both = { kind: "timeline", config: { calendar: true, steps: [{ text: "Train" }] } };
  expect(forVisitors([calendar, both])).toEqual({ seen: [both], kept: [calendar] });
});

test("counts the checks that need care, and says when one cannot wait", () => {
  const checks = (...said: string[]) => said.map((status) => ({ status }));
  expect(careOf(checks("ok", "off", "accepted", "unknown"))).toEqual({ count: 0, critical: false });
  expect(careOf(checks("ok", "warning", "critical"))).toEqual({ count: 2, critical: true });
});

describe("an amount in another currency", () => {
  const rates = { EUR: 1, USD: 1.25, JPY: 160 };
  it("goes by the euro", () => {
    expect(converted(100, "EUR", "USD", rates)).toBeCloseTo(125);
    expect(converted(50, "USD", "JPY", rates)).toBeCloseTo(6400);
    expect(converted(0, "JPY", "EUR", rates)).toBe(0);
  });
  it("is not told without a rate", () => {
    expect(converted(1, "EUR", "XXX", rates)).toBeNull();
    expect(converted(1, "XXX", "EUR", rates)).toBeNull();
  });
  it("knows currencies that people can pick", () => {
    expect(RATED[0]).toBe("EUR");
    expect(new Set(RATED).size).toBe(RATED.length);
    expect(RATED.filter((c) => !currencies.includes(c))).toEqual([]);
  });
});

describe("lists, votes, maps and buttons", () => {
  const items = [
    { id: "a", text: "Passports" },
    { id: "b", text: "Shoes" },
  ];

  it("keeps the name of a line whose words change, and of those that move", () => {
    expect(linesOf("Shoes\n\n Passports ", items)).toEqual([items[1], items[0]]);
    expect(linesOf("Both passports\nShoes", items)).toEqual([{ id: "a", text: "Both passports" }, items[1]]);
    expect(linesOf("Passports\nHat\nShoes", items)).toEqual([items[0], { text: "Hat" }, items[1]]);
  });

  it("puts what is ticked apart, by whom, and on the web without", () => {
    const { left, done } = listed({ items }, [{ item: "b", by: "Nora" }]);
    expect(left.map((i) => i.text)).toEqual(["Passports"]);
    expect(done).toEqual([{ id: "b", text: "Shoes", by: "Nora" }]);
    expect(listed({ items, done: ["a"] }).done.map((i) => i.id)).toEqual(["a"]);
  });

  it("counts votes, one's own apart", () => {
    const { choices, votes } = counted({ items }, [
      { item: "a", by: null },
      { item: "a", by: "Nora" },
      { item: "b", by: "Elias" },
    ]);
    expect(votes).toBe(3);
    expect(choices[0]).toMatchObject({ mine: true, names: ["Nora"], votes: 2 });
    expect(choices[1]).toMatchObject({ mine: false, names: ["Elias"], share: 1 / 3 });
  });

  it("puts a place on the map once, whether it is its own or that of the data", () => {
    const porto = { name: "Porto", lat: 41.15, lon: -8.61, day: "2027-05-01", note: "By train" };
    const lisbon = { name: "Lisbon", lat: 38.72, lon: -9.13 };
    const values = [
      { name: "stops", kind: "places", shape: {}, value: [porto, lisbon] },
      { name: "town", kind: "place", shape: {}, value: lisbon },
    ];
    expect(pointsOf({ places: [porto], values: ["stops", "town", "gone"] }, values, (d) => d)).toEqual([
      { lat: 41.15, lng: -8.61, label: "Porto", text: "2027-05-01 · By train" },
      { lat: 38.72, lng: -9.13, label: "Lisbon" },
    ]);
  });

  it("says what a button makes of data, within its limits", () => {
    const guests = { name: "guests", kind: "number", value: 9, shape: { min: 1, max: 10 } };
    const press = (by: object, value: object = {}) =>
      pressed({ name: "", act: "value", ...by }, { ...guests, ...value });
    expect(press({ add: 1 })).toBe(10);
    expect(press({ add: 1 }, { value: 10 })).toBeUndefined();
    expect(press({ add: 0.2 }, { value: 0.1, shape: {} })).toBe(0.3);
    expect(press({ set: 4 })).toBe(4);
    expect(press({}, { kind: "switch", value: true })).toBe(false);
    expect(press({})).toBeUndefined();
  });

  it("wants a name and an aim for every button", () => {
    expect(buttonsReady([])).toBe(false);
    expect(buttonsReady([{ name: "Go", act: "page" }])).toBe(false);
    expect(buttonsReady([{ name: " ", act: "ask", text: "What?" }])).toBe(false);
    expect(buttonsReady([{ name: "Go", act: "ask", text: "What?" }])).toBe(true);
  });
});

test("every kind is in a section of the window, in their order", () => {
  expect(TILE_GROUPS).toEqual(contract.groups);
  const all = grouped(TILE_KINDS);
  expect(all.map((g) => g.group)).toEqual([...TILE_GROUPS]);
  expect(all.flatMap((g) => g.kinds).sort()).toEqual([...TILE_KINDS].sort());
  expect(grouped(["clock"])).toEqual([{ group: "time", kinds: ["clock"] }]);
  expect(sizeOf("scene")).toEqual([5, 7]);
});

test("a 3D object is a model or a scene that Bragnan made", () => {
  expect(isSceneFile("model/gltf-binary", "shed.glb")).toBe(true);
  expect(isSceneFile("application/json", "Walk.scene.json")).toBe(true);
  expect(isSceneFile("application/json", "notes.json")).toBe(false);
});

describe("the days of a widget", () => {
  const today = "2027-02-28";
  const those = (when: When) =>
    ["2027-02-20", "2027-02-28", "2027-03-01", "2027-03-06", "2027-03-07", null].filter((d) =>
      isWhen(d, when, today),
    );

  it("keeps what is for them, and what is late is for today", () => {
    expect(those("today")).toEqual(["2027-02-20", "2027-02-28"]);
    expect(those("tomorrow")).toEqual(["2027-03-01"]);
    expect(those("week")).toEqual(["2027-02-20", "2027-02-28", "2027-03-01", "2027-03-06"]);
  });

  it("knows no others", () => {
    expect(whenOf({ when: "tomorrow" })).toBe("tomorrow");
    expect(whenOf({ when: "yesterday" })).toBeNull();
    expect(whenOf({})).toBeNull();
  });
});
