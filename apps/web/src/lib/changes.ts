import { EVERYTHING, type ChangeKind, type Changes } from "@bragnan/client/changes";
import type { QueryClient, QueryKey } from "@tanstack/react-query";
import {
  automationKeys,
  bankKeys,
  billingKeys,
  calendarKeys,
  computerKeys,
  fileKeys,
  goalsKey,
  guidanceKeys,
  healthKeys,
  memoryKeys,
  peopleKeys,
  taskKeys,
} from "./api";
import { copyKeys } from "./copies";
import { homesKeys } from "./home";
import { pageKeys } from "./pages";
import { inboxKeys, keys } from "./queryKeys";
import { threadKeys } from "./spaces";
import { tableKeys } from "./tables";
import { valueKeys } from "./values";

/** What is read again when something of a kind changed; `ids` when it is about these only. */
const READ: Record<ChangeKind, (ids: string[]) => QueryKey[]> = {
  inbox: () => [inboxKeys.all],
  // A reminder is an automation that runs once.
  automations: () => [automationKeys.all, inboxKeys.reminders],
  computers: () => [computerKeys.all],
  people: () => [peopleKeys.sent, peopleKeys.mine, peopleKeys.everyMember, peopleKeys.everyFound, keys.me],
  // What a value counts in a table is read again with it.
  tables: (ids) =>
    ids.length === 0
      ? [tableKeys.all, valueKeys.all]
      : [tableKeys.lists, tableKeys.pins, tableKeys.imports, ...ids.flatMap(tableKeys.of), valueKeys.all],
  // The rows it writes are said by the tables; the card of its import is read with it.
  copies: () => [copyKeys.all],
  guidance: () => [guidanceKeys.all, memoryKeys.everyContext],
  pages: (ids) => (ids.length === 0 ? [pageKeys.all] : [pageKeys.list, ...ids.map(pageKeys.one)]),
  threads: (ids) => (ids.length === 0 ? [threadKeys.all] : [threadKeys.lists, ...ids.map(threadKeys.one)]),
  // One that an agent proposes waits in the inbox.
  tasks: () => [taskKeys.all, inboxKeys.all],
  files: () => [fileKeys.all],
  calendar: () => [calendarKeys.all],
  // The map of what is remembered is read when it is opened: it is long to draw, and an import would draw it without end.
  memory: () => [
    memoryKeys.status,
    memoryKeys.everyItem,
    memoryKeys.finds,
    memoryKeys.everyPerson,
    memoryKeys.duplicates,
    memoryKeys.birthdays,
  ],
  health: () => [healthKeys.all],
  goals: () => [goalsKey],
  bank: () => [bankKeys.all],
  spending: () => [billingKeys.budgets, billingKeys.everyUsage],
  values: () => [valueKeys.all],
  homes: () => [homesKeys.all],
  comments: (ids) => (ids.length === 0 ? [fileKeys.everyComment] : ids.map(fileKeys.comments)),
};

/** Reads again what is on screen of what changed; the rest is, the next time it is shown. */
export function readAgain(qc: QueryClient, changes: Changes = EVERYTHING): void {
  for (const [kind, ids] of Object.entries(changes) as [ChangeKind, string[]][])
    for (const queryKey of READ[kind](ids)) void qc.invalidateQueries({ queryKey });
}
