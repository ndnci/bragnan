import { describe, expect, it } from "vitest";
import { parseMarkdown, type Block } from "./markdown";
import { fillIn, writeNumber } from "./measure";
import {
  answersAsMessage,
  askedBy,
  chartPoints,
  givenFor,
  lacking,
  misfit,
  readView,
  quantitiesAsMessage,
  quantityAfter,
  startingScope,
  type CardsView,
  viewContract,
  viewNames,
  type ChartView,
} from "./views";

const block = (name: string, body: unknown, closed = true): Extract<Block, { kind: "code" }> => ({
  kind: "code",
  lang: `view:${name}`,
  text: typeof body === "string" ? body : JSON.stringify(body),
  closed,
});

describe("an answer that needs something", () => {
  const options = [
    { label: "I give you my email", asks: [{ label: "Email", type: "text" as const }] },
    { label: "Next week", asks: [{ label: "Which day?", type: "date" as const, required: false }] },
    { label: "Later" },
  ];

  it("waits for it, unless the assistant says that it is not needed", () => {
    expect(askedBy(options, ["Later"])).toEqual([]);
    const fields = askedBy(options, ["I give you my email"]);
    expect(lacking(fields, {})).toBe(true);
    expect(lacking(fields, { 0: "  " })).toBe(true);
    expect(lacking(fields, { 0: "ada@example.test" })).toBe(false);
    expect(lacking(askedBy(options, ["Next week"]), {})).toBe(false);
  });

  it("leaves with what was given", () => {
    const fields = askedBy(options, ["I give you my email"]);
    const said = { yes: "Yes", no: "No" };
    expect(answersAsMessage("I give you my email", givenFor(fields, { 0: "ada@example.test" }), said)).toBe(
      "I give you my email\nEmail: ada@example.test",
    );
    expect(answersAsMessage("Later", [], said)).toBe("Later");
  });
});

describe("what an answer shows besides text", () => {
  it.each(viewNames)("%s: its example is one", (name) => {
    expect(readView(block(name, viewContract[name].example))).toEqual({
      state: "ready",
      view: { name, data: viewContract[name].example },
    });
  });

  it("is a block of Markdown", () => {
    const [found] = parseMarkdown('```view:facts\n{"items":[{"label":"Seat","value":"12A"}]}\n```');
    expect(readView(found as never)).toMatchObject({ state: "ready", view: { name: "facts" } });
    expect(readView({ kind: "code", lang: "json", text: "{}", closed: true })).toBeNull();
  });

  it("waits for its end, and is left as written when it does not fit", () => {
    expect(readView(block("stats", '{"items":[', false))).toEqual({ state: "writing", name: "stats" });
    for (const bad of ["{", {}, { items: [] }, { items: [{ label: "x" }] }, [1]])
      expect(readView(block("stats", bad))).toEqual({ state: "unknown" });
    expect(readView(block("teleport", {}))).toEqual({ state: "unknown" });
    expect(readView(block("toString", {}))).toEqual({ state: "unknown" });
  });

  it("leaves out a word it does not know where none was needed", () => {
    const boxes = { nodes: [{ id: "a", label: "Files", kind: "cloud" }], links: [] };
    expect(readView(block("diagram", boxes))).toMatchObject({
      state: "ready",
      view: { data: { nodes: [{ id: "a", label: "Files" }] } },
    });
    expect(readView(block("chart", { type: "spiral", series: [{ values: [1] }] }))).toEqual({
      state: "unknown",
    });
  });

  it("takes null for nothing, except in the cells of a table", () => {
    const table = { title: null, columns: [{ label: "A", unit: null }], rows: [[null]] };
    expect(readView(block("table", table))).toEqual({
      state: "ready",
      view: { name: "table", data: { columns: [{ label: "A" }], rows: [[null]] } },
    });
  });

  it("says what does not fit", () => {
    const { schema } = viewContract.map;
    expect(misfit(schema, { points: [{ lat: 120, lng: 0, label: "x" }] })).toBe("points[0].lat is over 90");
    expect(misfit(viewContract.sources.schema, { items: [{ title: "x", url: "javascript:1" }] })).toBe(
      "items[0].url is not written as expected",
    );
    let deep: unknown = { label: "x" };
    for (let i = 0; i < 100; i++) deep = { label: "x", items: [deep] };
    expect(misfit(viewContract.tree.schema, { items: [deep] })).toContain("too deep");
  });

  it("starts formulas with the values of the controls", () => {
    const controls = {
      inputs: [
        { name: "people", label: "People", type: "slider", value: 2 },
        { name: "back", label: "Return", type: "switch", value: true },
      ],
    };
    expect(startingScope([block("controls", controls)])).toEqual({ people: 2, back: 1 });
  });

  it("moves a quantity within its bounds, and says what was chosen", () => {
    const flour = { name: "flour", value: 1, step: 0.1, unit: "kg", max: 1.2 };
    const view: CardsView = {
      title: "Shopping",
      items: [
        { title: "Milk", quantity: { name: "milk", value: 2 } },
        { title: "Flour", quantity: flour },
        { title: "Eggs", quantity: { name: "eggs", value: 0 } },
        { title: "A bag" },
      ],
      total: { value: "= milk * 1.2", unit: "EUR" },
    };
    expect(quantityAfter(flour, 1.1, 1)).toBe(1.2);
    expect(quantityAfter(flour, 1.2, 1)).toBe(1.2);
    expect(quantityAfter({ name: "eggs", value: 0 }, 0, -1)).toBe(0);
    const scope = startingScope([block("cards", view)]);
    expect(scope).toEqual({ milk: 2, flour: 1, eggs: 0 });
    const write = (n: number, m: { unit?: string }) => writeNumber(n, m, "en");
    expect(quantitiesAsMessage(view, scope, write, "Total")).toBe(
      "Shopping\n- 2 × Milk\n- Flour: 1\u00a0kg\nTotal: €2.40",
    );
    expect(quantitiesAsMessage(view, { milk: 0, flour: 0 }, write, "Total")).toBeNull();
  });

  it("writes numbers as people do", () => {
    expect(writeNumber(34, { unit: "EUR" }, "en")).toBe("€34");
    expect(writeNumber(34.5, { unit: "EUR" }, "en")).toBe("€34.50");
    expect(writeNumber(1234.56, { unit: "km" }, "en")).toBe("1,235\u00a0km");
    expect(writeNumber(12.5, { unit: "%" }, "en")).toBe("12.5%");
    expect(writeNumber(0.12345, {}, "en")).toBe("0.1235");
    expect(writeNumber(2, { decimals: 2 }, "en")).toBe("2.00");
    const write = (n: number, m: object) => writeNumber(n, m, "en");
    expect(fillIn("For {= people} people: {= 34 * people | EUR}, {= nobody}", { people: 2 }, write)).toBe(
      "For 2 people: €68, {= nobody}",
    );
  });

  it("draws a formula along x, or at each label", () => {
    const chart: ChartView = {
      type: "line",
      series: [{ formula: "= a * x" }],
      x: { from: 0, to: 4, steps: 2 },
    };
    expect(chartPoints(chart, chart.series[0]!, { a: 3 })).toEqual([
      [0, 0],
      [2, 6],
      [4, 12],
    ]);
    expect(chartPoints({ ...chart, labels: [2026, 2027] }, chart.series[0]!, { a: 1 })).toEqual([
      [0, 2026],
      [1, 2027],
    ]);
  });
});
