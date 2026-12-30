import type { Release } from "./api";

/**
 * The versions before `release`, among those newer than this server's (newest first), whose changes need attention:
 * installing it makes their changes too, so their notes are to be read as well.
 */
export function readOnTheWay(newer: Release[], release: Release): string[] {
  const at = newer.indexOf(release);
  return at < 0 ? [] : newer.slice(at + 1).flatMap((r) => (r.breaking ? [r.version] : []));
}

/** Whether a version came before another one. A beta comes before its release; other words say nothing. */
export function isBefore(version: string, other: string): boolean {
  const read = (v: string) => /^(\d+)\.(\d+)\.(\d+)(-.+)?$/.exec(v);
  const [a, b] = [read(version), read(other)];
  if (!a || !b) return false;
  for (const i of [1, 2, 3]) if (a[i] !== b[i]) return Number(a[i]) < Number(b[i]);
  if (!a[4] || !b[4]) return Boolean(a[4]) && !b[4];
  return a[4].localeCompare(b[4], "en", { numeric: true }) < 0;
}

/** The first version nothing goes past by itself: it needs somebody to read its notes. */
export function waitsForSomeone(newer: Release[]): string | undefined {
  return newer.findLast((r) => r.breaking)?.version;
}
