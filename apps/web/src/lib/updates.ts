import type { Release } from "./api";

/**
 * The versions before `release`, among those newer than this server's (newest first), whose changes need attention:
 * installing it makes their changes too, so their notes are to be read as well.
 */
export function readOnTheWay(newer: Release[], release: Release): string[] {
  const at = newer.indexOf(release);
  return at < 0 ? [] : newer.slice(at + 1).flatMap((r) => (r.breaking ? [r.version] : []));
}

/** The first version nothing goes past by itself: it needs somebody to read its notes. */
export function waitsForSomeone(newer: Release[]): string | undefined {
  return newer.findLast((r) => r.breaking)?.version;
}
