import type { MemberBackup, MemberRestore } from "./api";

/** What a backup's card counts, in the order of its line. */
export const COUNTED = [
  "conversations",
  "memory",
  "documents",
  "people",
  "files",
  "tasks",
  "automations",
  "vault",
  "skills",
  "events",
  "apps",
] as const satisfies readonly (keyof MemberBackup["counts"])[];

/** The tables behind those: the others follow them (the messages of a conversation, the versions of a file). */
const TOLD = [
  "conversations",
  "memory_items",
  "sources",
  "people",
  "files",
  "tasks",
  "automations",
  "secrets",
  "skills",
  "calendar_events",
  "app_installs",
];

/** What going back did, in things a person knows. */
export function changesOf(report: MemberRestore["report"]) {
  const all = { back: 0, changed: 0, removed: 0 };
  for (const table of TOLD) {
    const c = report[table];
    if (!c) continue;
    all.back += c.back;
    all.changed += c.changed;
    all.removed += c.removed;
  }
  return all;
}

/** When a backup of the instance was made, from the name the installer gave its file. */
export function backupTime(file: string): string {
  const [, y, mo, d, h, mi, s] = /^bragnan-(\d{4})(\d\d)(\d\d)T(\d\d)(\d\d)(\d\d)Z/.exec(file) ?? [];
  return y ? `${y}-${mo}-${d}T${h}:${mi}:${s}Z` : new Date(0).toISOString();
}
