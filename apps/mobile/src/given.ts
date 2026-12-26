/**
 * What this phone can give the assistant, each time the person says so (ADR-0171). Nothing is read before the button is
 * pressed, nothing is read while the app is closed, and the phone asks for its own permission the first time.
 *
 * Expo Go does not have these parts: an app that is built does.
 */
import { isRunningInExpoGo, requireOptionalNativeModule } from "expo";
import { PermissionsAndroid, Platform } from "react-native";
import {
  contactGiven,
  eventsGiven,
  firstPlace,
  here,
  placeGiven,
  span,
  type ContactGiven,
  type EventGiven,
  type PhoneWant,
  type PlaceGiven,
} from "@bragnan/client/phone";

export type Given =
  | { what: "where"; phone: PlaceGiven }
  | { what: "contact"; phone: ContactGiven }
  | { what: "events"; phone: { events: EventGiven[] } }
  /** Some phones do not say whether the event was kept. */
  | { what: "add_event"; phone: { added: boolean | null } };

/** Why there is nothing: this app lacks the part, the phone refuses, or the person closed the window. */
export type Without = "unavailable" | "denied" | "closed";

type Contacts = typeof import("expo-contacts");
type Calendar = typeof import("expo-calendar");
type CalendarWindow = typeof import("expo-calendar/legacy");
type Location = typeof import("expo-location");
type Permission = { granted: boolean };

/** How old a position may be when only the area is asked, in milliseconds. */
const RECENT = 10 * 60_000;

async function where(precise: boolean): Promise<Given | Without> {
  if (!requireOptionalNativeModule("ExpoLocation")) return "unavailable";
  const location = require("expo-location") as Location;
  if (!(await location.requestForegroundPermissionsAsync()).granted) return "denied";
  const now = (accuracy: import("expo-location").Accuracy) => () =>
    location.getCurrentPositionAsync({ accuracy });
  // The area is found without the satellites when the phone can: many cannot, with Google's own location turned off.
  const { coords } = await firstPlace(
    precise
      ? [now(location.Accuracy.High)]
      : [
          () => location.getLastKnownPositionAsync({ maxAge: RECENT }),
          now(location.Accuracy.Low),
          now(location.Accuracy.High),
        ],
  );
  return { what: "where", phone: placeGiven(coords, precise) };
}

async function contact(): Promise<Given | Without> {
  // The package gives no way to ask for the permission: its native half does.
  const native = requireOptionalNativeModule<{ requestPermissionsAsync(): Promise<Permission> }>(
    "ExpoContactsNext",
  );
  if (!native) return "unavailable";
  if (!(await native.requestPermissionsAsync()).granted) return "denied";
  const { Contact, ContactField: F } = require("expo-contacts") as Contacts;
  const chosen = await Contact.presentPicker();
  if (!chosen) return "closed";
  const details = await chosen.getDetails([F.FULL_NAME, F.PHONES, F.EMAILS, F.ADDRESSES]);
  return { what: "contact", phone: contactGiven(details) };
}

/** On Android the package wants to write as well, which this app never asks for: the phone is asked to read, alone. */
async function mayReadCalendars(calendar: Calendar): Promise<boolean> {
  if (Platform.OS !== "android") return (await calendar.requestCalendarPermissions()).granted;
  const { READ_CALENDAR } = PermissionsAndroid.PERMISSIONS;
  return (await PermissionsAndroid.request(READ_CALENDAR)) === PermissionsAndroid.RESULTS.GRANTED;
}

async function events(from: string, to: string): Promise<Given | Without> {
  if (isRunningInExpoGo() || !requireOptionalNativeModule("CalendarNext")) return "unavailable";
  const calendar = require("expo-calendar") as Calendar;
  if (!(await mayReadCalendars(calendar))) return "denied";
  const all = await calendar.getCalendars(calendar.EntityTypes.EVENT);
  const found = all.length > 0 ? await calendar.listEvents(all, ...span(from, to)) : [];
  return { what: "events", phone: { events: eventsGiven(found, Platform.OS === "android") } };
}

async function addEvent(e: Extract<PhoneWant, { what: "add_event" }>): Promise<Given | Without> {
  if (!requireOptionalNativeModule("ExpoCalendar")) return "unavailable";
  // The newer functions of the package read the calendars before they add to one. These open the window of the phone
  // alone, which needs no permission, except on an iPhone before iOS 17.
  const calendar = require("expo-calendar/legacy") as CalendarWindow;
  const old = Platform.OS === "ios" && Number.parseInt(String(Platform.Version), 10) < 17;
  if (old && !(await calendar.requestCalendarPermissionsAsync()).granted) return "denied";
  const { action } = await calendar.createEventInCalendarAsync(
    {
      title: e.title,
      ...allDayOr(e),
      allDay: e.all_day,
      location: e.place ?? undefined,
      notes: e.notes ?? undefined,
    },
    { startNewActivityTask: false },
  );
  return { what: "add_event", phone: { added: Platform.OS === "ios" ? action === "saved" : null } };
}

/** Android keeps the days of an event from midnight to midnight in Greenwich, and ends it the day after its last one. */
function allDayOr(e: { from: string; to: string; all_day: boolean }): { startDate: Date; endDate: Date } {
  if (!e.all_day || Platform.OS !== "android") return { startDate: here(e.from), endDate: here(e.to) };
  const end = new Date(`${e.to}T00:00Z`);
  end.setUTCDate(end.getUTCDate() + 1);
  return { startDate: new Date(`${e.from}T00:00Z`), endDate: end };
}

/** Gets what is asked, or says why not. Throws when the phone fails. */
export function give(want: PhoneWant): Promise<Given | Without> {
  switch (want.what) {
    case "where":
      return where(want.precise);
    case "contact":
      return contact();
    case "events":
      return events(want.from, want.to);
    case "add_event":
      return addEvent(want);
  }
}
