/** A member's own backups (ADR-0136), as every client tells them. */
import type { Schemas } from "@bragnan/sdk";

type MemberBackup = Schemas["MemberBackup"];
type MemberRestore = Schemas["MemberRestore"];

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

const UNDER_WAY = ["waiting", "saving", "running"];

/** Whether a backup is being made, or gone back to. */
export const underWay = (x: { status: string }) => UNDER_WAY.includes(x.status);
