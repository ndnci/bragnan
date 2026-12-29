import { describe, expect, it } from "vitest";
import {
  dataState,
  timeOf,
  canBeLookedAt,
  canGoOn,
  ofCard,
  ofTable,
  percentOf,
  reasonOf,
  stepsOf,
  waitOf,
  type DataCopy,
} from "./copies";

const copy = (over: Partial<DataCopy> = {}): DataCopy => ({
  id: "c1",
  service: "Notion",
  table_id: "t1",
  table_name: "Projects",
  conversation_id: "v1",
  import_id: "i1",
  card: "notion",
  status: "running",
  pages: 2,
  total: 200,
  copied: 90,
  skipped: 10,
  emptied: 0,
  notes: [],
  resume_at: null,
  error_code: null,
  error_said: null,
  created_at: "2026-12-29T10:00:00Z",
  updated_at: "2026-12-29T10:00:00Z",
  ...over,
});
const states = (c: DataCopy) => stepsOf(c).map((s) => s.state);

describe("a copy of data", () => {
  it("says how far it is, never that it is over before it is", () => {
    expect(percentOf(copy())).toBe(50);
    expect(percentOf(copy({ copied: 500 }))).toBe(99);
    expect(percentOf(copy({ total: null }))).toBeNull();
    expect(percentOf(copy({ total: null, status: "done" }))).toBe(100);
  });

  it("shows the step that is wrong", () => {
    expect(states(copy())).toEqual(["done", "done", "now", "waits"]);
    expect(states(copy({ status: "done" }))).toEqual(["done", "done", "done", "done"]);
    expect(states(copy({ status: "stuck", error_code: "refused" }))).toEqual([
      "done",
      "done",
      "wrong",
      "waits",
    ]);
    expect(states(copy({ status: "stuck", error_code: "key_refused" }))).toEqual([
      "wrong",
      "done",
      "waits",
      "waits",
    ]);
    expect(states(copy({ status: "stuck", error_code: "table_gone", table_id: null }))).toEqual([
      "done",
      "wrong",
      "waits",
      "waits",
    ]);
  });

  it("waits by itself until an hour, and offers only what helps", () => {
    expect(waitOf(copy())).toBeNull();
    const until = "2026-12-29T11:00:00Z";
    expect(waitOf(copy({ resume_at: until, error_code: "rate_limited" }))).toEqual({
      why: "rate_limited",
      until,
    });
    expect(reasonOf(copy({ error_code: "of a later version" }))).toBe("failed");
    const stuck = (error_code: string, over = {}) => copy({ status: "stuck", error_code, ...over });
    expect(canBeLookedAt(stuck("refused"))).toBe(true);
    expect(canBeLookedAt(stuck("key_refused"))).toBe(false);
    expect(canBeLookedAt(stuck("table_full"))).toBe(false);
    expect(canGoOn(stuck("table_gone", { table_id: null }))).toBe(false);
    expect(canGoOn(copy({ status: "stopped" }))).toBe(true);
    expect(canGoOn(copy({ status: "done" }))).toBe(false);
  });

  it("is found by its table and by its card, the newest of each", () => {
    const all = [copy({ id: "new" }), copy({ id: "old" }), copy({ id: "other", table_id: "t2" })];
    expect(ofTable(all, "t1")?.id).toBe("new");
    expect(ofCard(all, "i1", "notion").map((c) => c.id)).toEqual(["new", "other"]);
    expect(ofCard(all, "i1", "calendar")).toEqual([]);
    expect(ofCard(undefined, "i1", "notion")).toEqual([]);
  });

  it("has a card that is not done before its data is there", () => {
    expect(dataState([])).toBeNull();
    expect(dataState([copy({ status: "done" })])).toBeNull();
    expect(dataState([copy({ status: "done" }), copy()])).toBe("copying");
    expect(dataState([copy(), copy({ status: "stuck" })])).toBe("held");
    expect(dataState([copy({ status: "stopped" })])).toBe("held");
  });

  it("says the day it goes on only when it is another one", () => {
    const now = new Date(2026, 11, 29, 14, 0);
    expect(timeOf(new Date(2026, 11, 29, 15, 33).toISOString(), now)).not.toHaveProperty("weekday");
    expect(timeOf(new Date(2026, 11, 30, 2, 0).toISOString(), now)).toHaveProperty("weekday", "long");
  });
});
