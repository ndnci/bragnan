import { describe, expect, it } from "vitest";
import {
  contactGiven,
  eventLines,
  eventsGiven,
  firstPlace,
  momentOf,
  placeGiven,
  span,
  wantOf,
  whenOf,
} from "./phone";

describe("what a phone gives", () => {
  it("is no closer than what was asked", () => {
    const at = { latitude: 48.85678, longitude: 2.35123, accuracy: 12 };
    expect(placeGiven(at, true)).toEqual(at);
    expect(placeGiven(at, false)).toEqual({ latitude: 48.86, longitude: 2.35, accuracy: 1000 });
    expect(placeGiven({ ...at, accuracy: 5000 }, false).accuracy).toBe(5000);
    expect(placeGiven({ ...at, accuracy: null }, false).accuracy).toBe(1000);
  });

  it("stops looking for a position that does not come", async () => {
    const never = () => new Promise<null>(() => {});
    const nothing = async () => null;
    const broken = () => Promise.reject(new Error("no provider"));
    expect(await firstPlace([nothing, broken, never, async () => "here"], 5)).toBe("here");
    await expect(firstPlace([never, never], 5)).rejects.toThrow();
  });

  it("covers whole days, on the clock of the phone", () => {
    const [from, to] = span("2026-12-26", "2026-12-31");
    expect([momentOf(from), momentOf(to)]).toEqual(["2026-12-26T00:00", "2026-12-31T23:59"]);
  });

  it("tells events in order, with the days of those that last all day", () => {
    const events = eventsGiven(
      [
        {
          title: "Dinner",
          startDate: new Date(2026, 11, 27, 19, 30),
          endDate: new Date(2026, 11, 27, 22),
          location: " Lyon ",
        },
        {
          title: "Holidays",
          startDate: "2026-12-26T00:00:00.000Z",
          endDate: "2026-12-29T00:00:00.000Z",
          allDay: true,
        },
      ],
      true,
    );
    expect(events).toEqual([
      { title: "Holidays", from: "2026-12-26", to: "2026-12-28", all_day: true, place: null },
      { title: "Dinner", from: "2026-12-27T19:30", to: "2026-12-27T22:00", all_day: false, place: "Lyon" },
    ]);
    const oneDay = {
      startDate: new Date(2026, 11, 26),
      endDate: new Date(2026, 11, 26, 23, 59),
      allDay: true,
    };
    expect(eventsGiven([oneDay], false)[0]).toMatchObject({
      title: "",
      from: "2026-12-26",
      to: "2026-12-26",
    });
  });

  it("holds the numbers and the addresses of a contact, and nothing else of it", () => {
    const contact = {
      fullName: "Ada Lovelace",
      phones: [{ number: "+33 1" }, { number: "+33 1" }, { number: null }],
      emails: [{ address: "ada@example.org" }],
      addresses: [{ street: "1 rue de Lyon", postcode: "69001", city: "Lyon", country: null }],
      note: "a secret",
    };
    expect(contactGiven(contact)).toEqual({
      name: "Ada Lovelace",
      phones: ["+33 1"],
      emails: ["ada@example.org"],
      addresses: ["1 rue de Lyon, 69001, Lyon"],
    });
    expect(contactGiven({})).toEqual({ name: "", phones: [], emails: [], addresses: [] });
  });
});

describe("what is asked of a phone", () => {
  const say = (d: Date, how: Intl.DateTimeFormatOptions) =>
    new Intl.DateTimeFormat("en-GB", how).format(d).replace(/\s/g, " ");

  it("says when an event is, without repeating its day", () => {
    const timed = { from: "2026-12-27T19:30", to: "2026-12-27T22:00", all_day: false };
    expect(whenOf(timed, say)).toBe("27 Dec 2026, 19:30 – 22:00");
    expect(whenOf({ ...timed, to: "2026-12-28T01:00" }, say)).toBe("27 Dec 2026, 19:30 – 28 Dec 2026, 01:00");
    expect(whenOf({ from: "2026-12-27", to: "2026-12-27", all_day: true }, say)).toBe("27 Dec 2026");
    expect(whenOf({ from: "2026-12-27", to: "2026-12-29", all_day: true }, say)).toBe(
      "27 Dec 2026 – 29 Dec 2026",
    );
  });

  it("names it", () => {
    expect(wantOf({ what: "where", precise: false }, say)[0]).toBe("where");
    expect(wantOf({ what: "where", precise: true }, say)[0]).toBe("wherePrecise");
    expect(wantOf({ what: "contact", name: "Ada" }, say)).toEqual(["contactNamed", { name: "Ada" }]);
    expect(wantOf({ what: "contact" }, say)[0]).toBe("contact");
    expect(wantOf({ what: "events", from: "2026-12-26", to: "2026-12-31" }, say)).toEqual([
      "events",
      { from: "26 Dec 2026", to: "31 Dec 2026" },
    ]);
    const dentist = {
      what: "add_event",
      title: "Dentist",
      from: "2026-12-28T09:00",
      to: "2026-12-28T09:30",
      all_day: false,
      place: null,
      notes: "Bring the card",
    } as const;
    expect(eventLines(dentist, say)).toEqual(["Dentist", "28 Dec 2026, 09:00 – 09:30", "Bring the card"]);
    expect(eventLines({ what: "where", precise: true }, say)).toEqual([]);
  });
});
