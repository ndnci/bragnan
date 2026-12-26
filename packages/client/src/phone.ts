/**
 * What the assistant asks of the person's phone (ADR-0171), and the shape of what the phone answers. Days and times are
 * those of its clock: `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM`. The server checks all of it again (`crates/agent/src/asks.rs`).
 */

export type PhoneWant =
  | { what: "where"; precise: boolean }
  | { what: "contact"; name?: string | null }
  | { what: "events"; from: string; to: string }
  | {
      what: "add_event";
      title: string;
      from: string;
      to: string;
      all_day: boolean;
      place?: string | null;
      notes?: string | null;
    };

export interface PhoneAsks {
  /** In the words of the assistant. */
  why: string;
  want: PhoneWant;
}

export interface PlaceGiven {
  latitude: number;
  longitude: number;
  accuracy: number | null;
}

export interface ContactGiven {
  name: string;
  phones: string[];
  emails: string[];
  addresses: string[];
}

export interface EventGiven {
  title: string;
  from: string;
  to: string;
  all_day: boolean;
  place: string | null;
}

/** How rough a place is when its area is enough, in meters. */
const ROUGH = 1000;

const two = (n: number) => String(n).padStart(2, "0");

export const dayOf = (d: Date) => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
export const momentOf = (d: Date) => `${dayOf(d)}T${two(d.getHours())}:${two(d.getMinutes())}`;

/** A day or a moment as the clock of the phone has it. `T00:00` keeps a day from being read as one of Greenwich. */
export const here = (said: string) => new Date(said.includes("T") ? said : `${said}T00:00`);

/** From the beginning of the first day to the end of the last one. */
export function span(from: string, to: string): [Date, Date] {
  const end = here(to);
  end.setDate(end.getDate() + 1);
  return [here(from), new Date(end.getTime() - 60_000)];
}

/** Where the phone is, no closer than what was asked. */
export function placeGiven(
  at: { latitude: number; longitude: number; accuracy: number | null },
  precise: boolean,
): PlaceGiven {
  if (precise) return { latitude: at.latitude, longitude: at.longitude, accuracy: at.accuracy };
  const rough = (x: number) => Math.round(x * 100) / 100;
  return {
    latitude: rough(at.latitude),
    longitude: rough(at.longitude),
    accuracy: Math.max(at.accuracy ?? 0, ROUGH),
  };
}

/** How long each way of finding a position may take, in milliseconds. */
const PLACE_WAIT = 15_000;

/**
 * The position, by the first way that finds it. Without a satellite nor a network that knows where it is, a phone may
 * never answer: each way then has its time, and the last one ends with an error.
 */
export async function firstPlace<T>(ways: (() => Promise<T | null>)[], wait = PLACE_WAIT): Promise<T> {
  for (const way of ways) {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<null>((done) => {
      timer = setTimeout(() => done(null), wait);
    });
    const found = await Promise.race([way().catch(() => null), late]);
    clearTimeout(timer);
    if (found) return found;
  }
  throw new Error("This phone does not find where it is.");
}

/** An event as the calendars of a phone give it. */
export interface PhoneEvent {
  title?: string | null;
  startDate: string | Date;
  endDate: string | Date;
  allDay?: boolean;
  location?: string | null;
}

/**
 * The events of a phone, in order. `utcDays`: Android keeps an event that lasts all day from midnight to midnight in
 * Greenwich, wherever the phone is.
 */
export function eventsGiven(events: readonly PhoneEvent[], utcDays: boolean): EventGiven[] {
  const day = (d: Date) => (utcDays ? d.toISOString().slice(0, 10) : dayOf(d));
  return events
    .map((e) => ({ e, from: new Date(e.startDate), to: new Date(e.endDate) }))
    .sort((a, b) => a.from.getTime() - b.from.getTime())
    .map(({ e, from, to }) => {
      // It ends at the midnight that follows its last day.
      const last = new Date(Math.max(from.getTime(), to.getTime() - 1));
      return {
        title: e.title ?? "",
        from: e.allDay ? day(from) : momentOf(from),
        to: e.allDay ? day(last) : momentOf(to),
        all_day: e.allDay === true,
        place: e.location?.trim() || null,
      };
    });
}

const filled = (all: readonly (string | null | undefined)[]) => [
  ...new Set(all.map((s) => s?.trim() ?? "").filter(Boolean)),
];

/** A contact as a phone gives it: its name, its numbers, and its addresses, once each. */
export function contactGiven(c: {
  fullName?: string | null;
  phones?: readonly { number?: string | null }[] | null;
  emails?: readonly { address?: string | null }[] | null;
  addresses?:
    | readonly {
        street?: string | null;
        postcode?: string | null;
        city?: string | null;
        country?: string | null;
      }[]
    | null;
}): ContactGiven {
  return {
    name: c.fullName?.trim() ?? "",
    phones: filled((c.phones ?? []).map((p) => p.number)),
    emails: filled((c.emails ?? []).map((e) => e.address)),
    addresses: filled(
      (c.addresses ?? []).map((a) => filled([a.street, a.postcode, a.city, a.country]).join(", ")),
    ),
  };
}

/** How a day or a moment is written. */
export interface Written {
  dateStyle?: "medium";
  timeStyle?: "short";
  timeZone: "UTC";
}

/** When something is, in the words of `say`: the clock is the one of the phone, whatever the zone of the reader. */
export function whenOf(
  e: { from: string; to: string; all_day: boolean },
  say: (d: Date, how: Written) => string,
): string {
  const at = (said: string) => new Date(said.includes("T") ? `${said}Z` : `${said}T00:00Z`);
  const timeZone = "UTC" as const;
  const day = { dateStyle: "medium", timeZone } as const;
  const time = { timeStyle: "short", timeZone } as const;
  const same = e.from.slice(0, 10) === e.to.slice(0, 10);
  const from = say(at(e.from), e.all_day ? day : { ...day, ...time });
  if (e.all_day && same) return from;
  return `${from} – ${say(at(e.to), e.all_day ? day : same ? time : { ...day, ...time })}`;
}

/** What is asked: the text that says it (`run.phone.want`), and what this text names. */
export function wantOf(w: PhoneWant, say: (d: Date, how: Written) => string) {
  const day = (said: string) => whenOf({ from: said, to: said, all_day: true }, say);
  switch (w.what) {
    case "where":
      return [w.precise ? "wherePrecise" : "where", {}] as const;
    case "contact":
      return w.name ? (["contactNamed", { name: w.name }] as const) : (["contact", {}] as const);
    case "events":
      return ["events", { from: day(w.from), to: day(w.to) }] as const;
    case "add_event":
      return ["add_event", {}] as const;
  }
}

/** The lines of an event to add. */
export function eventLines(w: PhoneWant, say: (d: Date, how: Written) => string): string[] {
  return w.what === "add_event" ? filled([w.title, whenOf(w, say), w.place, w.notes]) : [];
}
