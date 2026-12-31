import { describe, expect, it } from "vitest";
import {
  dayAway,
  daysOf,
  eventSteps,
  hourIn,
  momentOf,
  ownSteps,
  ROWS_AHEAD,
  ROWS_BEHIND,
  rowsAsked,
  sharedSteps,
  stepColumns,
  timelineReady,
} from "./timeline";

describe("a timeline of a page", () => {
  it("puts what is written in the order of the days, whatever the order it was written in", () => {
    const { behind, ahead } = daysOf(
      [
        { text: "Dinner", day: "2027-05-02", time: "20:00" },
        { text: "Buy a map" },
        { text: "Train", day: "2027-05-01", time: "09:30" },
        { text: "Tower", day: "2027-05-02", time: "10:00" },
        { text: "Free day", day: "2027-05-02" },
        { text: "Book", day: "2027-04-01" },
      ],
      "2027-05-01",
    );
    expect(behind.map((d) => d.day)).toEqual(["2027-04-01"]);
    expect(ahead.map((d) => [d.day, d.steps.map((s) => s.text)])).toEqual([
      ["2027-05-01", ["Train"]],
      ["2027-05-02", ["Free day", "Tower", "Dinner"]],
      [null, ["Buy a map"]],
    ]);
  });

  it("follows the days of the data", () => {
    const values = [
      { name: "party_day", label: "Party day", kind: "date", value: "2027-06-12", shape: {} },
      {
        name: "stops",
        label: "Stops",
        kind: "places",
        value: [
          { name: "Tower", lat: 1, lon: 2, day: "2027-05-01", note: "Early" },
          { name: "Museum", lat: 1, lon: 2 },
        ],
        shape: {},
      },
      { name: "later", label: "Later", kind: "date", value: null, shape: {} },
    ];
    expect(sharedSteps(["party_day", "stops", "later", "gone"], values)).toEqual([
      { day: "2027-06-12", text: "Party day" },
      { day: "2027-05-01", text: "Tower", note: "Early" },
    ]);
  });

  it("reads the columns of a table, and says when the one with the day is gone", () => {
    const fields = [
      { key: "due", kind: "date" },
      { key: "name", kind: "text" },
      { key: "why", kind: "long_text" },
    ];
    const read = stepColumns({ day_field: "due", note_field: "why" }, fields);
    expect([read?.day.key, read?.what?.key, read?.note?.key]).toEqual(["due", "name", "why"]);
    expect(stepColumns({ day_field: "gone" }, fields)).toBeNull();
    expect(stepColumns({ day_field: "name" }, fields)).toBeNull();
  });

  it("asks a table for what comes, the closest first, and for the last ones that are behind", () => {
    const town = { field: "town", op: "is", value: "Lisbon" };
    const { ahead, behind } = rowsAsked("due", [town]);
    expect(ahead).toEqual({
      also: [town, { field: "due", op: "at_least", value: "today" }],
      sort: [{ field: "due", descending: false }],
      limit: ROWS_AHEAD,
    });
    expect([behind.sort[0]!.descending, behind.limit]).toEqual([true, ROWS_BEHIND]);
  });

  it("gives an instant the day it is for the person, and a day no zone", () => {
    const parts = () => ({ date: "2027-05-02", time: "00:30" });
    expect(momentOf("2027-05-01", parts)).toEqual({ day: "2027-05-01" });
    expect(momentOf("2027-05-01T22:30:00Z", parts)).toEqual({ day: "2027-05-02", time: "00:30" });
    expect(momentOf("soon", parts)).toBeNull();
    expect(momentOf(null, parts)).toBeNull();
  });

  it("fills the texts somebody wrote, never those of a row", () => {
    const fill = (text: string) => text.replace("{{guests}}", "24");
    const parts = () => ({ date: "2027-05-02", time: "00:30" });
    const steps = [
      { text: "Table for {{guests}}", day: "2027-05-01", note: "{{guests}} chairs" },
      { text: "{{guests}}", at: "2027-05-01T22:30:00Z" },
    ];
    expect(ownSteps(steps, fill, parts)).toEqual([
      { text: "Table for 24", day: "2027-05-01", note: "24 chairs" },
      { text: "{{guests}}", day: "2027-05-02", time: "00:30" },
    ]);
  });

  it("reads a time as people type it", () => {
    expect(["9", "9:30", "09h30", "23.05", "24:00", "9:75", "soon", ""].map(hourIn)).toEqual([
      "09:00",
      "09:30",
      "09:30",
      "23:05",
      undefined,
      undefined,
      undefined,
      undefined,
    ]);
  });

  it("has the events of the calendar, one that goes on being today", () => {
    const event = (title: string, start: string, end: string, more = {}) => ({
      event_id: title,
      title,
      start,
      end,
      all_day: false,
      ...more,
    });
    const steps = eventSteps(
      [
        event("Dentist", "2027-05-03T07:30:00Z", "2027-05-03T08:00:00Z", { location: "Main street" }),
        event("Fair", "2027-04-29T00:00:00Z", "2027-05-02T00:00:00Z", { all_day: true }),
        event("Course", "2027-04-28T00:00:00Z", "2027-05-01T00:00:00Z", { all_day: true }),
        event("Night train", "2027-04-30T20:00:00Z", "2027-05-01T06:00:00Z"),
      ],
      "2027-05-01",
      (at) => ({ date: at.slice(0, 10), time: at.slice(11, 16) }),
    );
    expect(steps).toEqual([
      { day: "2027-05-03", time: "07:30", text: "Dentist", note: "Main street", event: "Dentist" },
      { day: "2027-05-01", text: "Fair", event: "Fair" },
      { day: "2027-04-28", text: "Course", event: "Course" },
      { day: "2027-05-01", text: "Night train", event: "Night train" },
    ]);
  });

  it("is ready once each step says something, or once it follows something", () => {
    expect(timelineReady({})).toBe(false);
    expect(timelineReady({ steps: [{ text: " " }] })).toBe(false);
    expect(timelineReady({ steps: [{ text: "Train" }] })).toBe(true);
    expect(timelineReady({ table_id: "t" })).toBe(false);
    expect(timelineReady({ table_id: "t", day_field: "due" })).toBe(true);
    expect(timelineReady({ values: ["stops"] })).toBe(true);
    expect(timelineReady({ calendar: true })).toBe(true);
  });

  it("says how far a day is as people say it", () => {
    expect(dayAway("en", "2027-05-01", "2027-05-01")).toBe("today");
    expect(dayAway("en", "2027-05-02", "2027-05-01")).toBe("tomorrow");
    expect(dayAway("en", "2027-05-07", "2027-05-01")).toBe("in 6 days");
    expect(dayAway("en", "2027-04-30", "2027-05-01")).toBe("yesterday");
  });
});
