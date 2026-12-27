/**
 * The time zone of this device beside the one of the account (ADR-0227): what the web app and the phone app do about it.
 */

/** Zones a device gives when it does not know where it is, or does not want to say. */
const NOWHERE = /^(etc\/|utc$|gmt|uct$|zulu$|universal$|greenwich$|factory$)/i;

/** The zone this device goes by, or nothing when it does not say one of a place. */
export function deviceZone(): string | null {
  try {
    const zone = new Intl.DateTimeFormat().resolvedOptions().timeZone;
    return zone && !NOWHERE.test(zone) ? zone : null;
  } catch {
    return null;
  }
}

/** `America/Indiana/Knox` reads "Knox, Indiana": the city first, then what tells two of them apart. */
export function cityOf(zone: string): string {
  const [, ...places] = zone.split("/");
  return (places.length ? places.reverse().join(", ") : zone).replaceAll("_", " ");
}

/** What the clocks of each zone show at these instants, or nothing for a zone this device does not know. */
function clocks(zone: string, instants: Date[]): string | null {
  try {
    const clock = new Intl.DateTimeFormat("en-US", {
      timeZone: zone,
      hourCycle: "h23",
      month: "numeric",
      day: "numeric",
      hour: "numeric",
      minute: "numeric",
    });
    return instants.map((at) => clock.format(at)).join();
  } catch {
    return null;
  }
}

/** Whether both zones show the same time now and every month of the year to come: Paris and Brussels do. */
export function sameHours(a: string, b: string, now = new Date()): boolean {
  if (a === b) return true;
  const instants = Array.from({ length: 13 }, (_, month) => {
    // Months of thirty days: which day it is does not matter, and no month is jumped over.
    return new Date(now.getTime() + month * 30 * 86_400_000);
  });
  const there = clocks(a, instants);
  return there !== null && there === clocks(b, instants);
}

/** What the account says of its zone. An older instance does not send the last two. */
export interface AccountZone {
  timezone: string;
  /** Nobody chose it: the installer or a directory made the account. */
  guessed?: boolean;
  /** The zone of a device the person chose not to follow, empty for none. */
  kept?: string;
}

/**
 * - `adopt`: nobody chose the zone of the account, the one of this device is taken without asking;
 * - `ask`: they show different times, and the person was not asked about this one yet.
 */
export type ZoneCase = "adopt" | "ask" | null;

export function zoneCase(account: AccountZone, device: string | null, now = new Date()): ZoneCase {
  if (!device || account.kept === undefined) return null;
  if (account.guessed) return "adopt";
  if (account.kept && sameHours(account.kept, device, now)) return null;
  return sameHours(account.timezone, device, now) ? null : "ask";
}
