import { describe, expect, it } from "vitest";
import {
  followed,
  inUnits,
  liveProblem,
  namedValues,
  nextReading,
  repairedBy,
  withOwn,
  type LiveReading,
} from "./live";
import { readView, viewOf } from "./views";

const ready: LiveReading = { state: "ready", keep: 300, every: 60, asks: "GET /orders", data: {} };

describe("a view that reads an API", () => {
  it("is read again by itself only when it was asked to, and stops when the API keeps failing", () => {
    let view = followed(ready);
    expect(nextReading(view)).toBe(60_000);
    expect(nextReading(followed({ ...ready, every: 0 }))).toBe(false);
    const tries = [];
    while (nextReading(view) && tries.length < 50) {
      view = followed({ ...ready, problem: "unreachable" }, view);
      tries.push(view.failures);
    }
    expect(tries).toEqual([1, 2, 3]);
    expect(nextReading(followed(ready, view))).toBe(60_000);
  });

  it("does not wait for ever for somebody else to read it", () => {
    let view = followed({ ...ready, state: "reading" });
    let waited = 1;
    while (nextReading(view) && waited < 50) {
      view = followed({ ...ready, state: "reading" }, view);
      waited += 1;
    }
    expect(waited).toBe(10);
  });

  it("waits for the person to say yes", () => {
    expect(nextReading(followed({ ...ready, state: "ask" }))).toBe(false);
  });

  it("offers the time the assistant wrote among the others", () => {
    expect(withOwn([0, 60, 300], 120)).toEqual([0, 60, 120, 300]);
    expect(withOwn([0, 60, 300], 60)).toEqual([0, 60, 300]);
    expect([30, 90, 120, 5400, 7200, 604_800].map((s) => Object.values(inUnits(s)).join(" "))).toEqual([
      "seconds 30",
      "seconds 90",
      "minutes 2",
      "minutes 90",
      "hours 2",
      "days 7",
    ]);
  });

  it("knows every problem, those of a later server too", () => {
    expect(liveProblem("timeout")).toBe("timeout");
    expect(liveProblem("something_new")).toBe("refused");
    expect(liveProblem(null)).toBeNull();
    // An API that refuses the address of the server is reached another way, not with another key.
    expect(repairedBy("address_refused")).toBe("waysOut");
    expect(repairedBy("unreachable")).toBeNull();
  });

  it("is told apart from a view the answer holds whole", () => {
    const body = (more: object) =>
      JSON.stringify({ columns: [{ label: "Order" }], source: { api: "shop", path: "/orders" }, ...more });
    const read = (text: string, name = "table") =>
      readView({ kind: "code", lang: `view:${name}`, text, closed: true });
    const text = body({ title: "Orders", rows: { each: "/orders", give: ["{{/number}}"] } });
    expect(read(text)).toEqual({ state: "live", name: "table", title: "Orders", api: "shop" });
    // A form asks: it has nothing to read. Nor is a source without an API one.
    expect(read(text, "form")).toEqual({ state: "unknown" });
    expect(read(JSON.stringify({ source: { path: "/orders" }, columns: [], rows: [] }))).toEqual({
      state: "unknown",
    });
  });

  it("is drawn only when what came fits", () => {
    expect(viewOf("facts", { items: [{ label: "Total", value: "12" }] })?.name).toBe("facts");
    expect(viewOf("facts", { items: "none" })).toBeNull();
  });
});

it("a form sends its values by the names of its fields, each as its type", () => {
  const fields = [
    { name: "email", label: "Email", type: "text" },
    { name: "seats", label: "Seats", type: "number" },
    { name: "window", label: "By the window", type: "switch" },
    { label: "Said to nobody", type: "text" },
    { name: "note", label: "Note", type: "long" },
  ] as const;
  expect(namedValues(fields, { 0: "ada@example.test", 1: "2", 3: "x", 4: "" })).toEqual({
    email: "ada@example.test",
    seats: 2,
    window: false,
  });
});
