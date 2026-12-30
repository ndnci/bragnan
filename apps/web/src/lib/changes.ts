import { EVERYTHING, type ChangeKind, type Changes } from "@bragnan/client/changes";
import type { QueryClient, QueryKey } from "@tanstack/react-query";
import { automationKeys, computerKeys, fileKeys, guidanceKeys, memoryKeys, peopleKeys } from "./api";
import { copyKeys } from "./copies";
import { pageKeys } from "./pages";
import { inboxKeys, keys } from "./queryKeys";
import { tableKeys } from "./tables";

/** What is read again when something of a kind changed; `ids` when it is about these only. */
const READ: Record<ChangeKind, (ids: string[]) => QueryKey[]> = {
  inbox: () => [inboxKeys.all],
  automations: () => [automationKeys.all],
  computers: () => [computerKeys.all],
  people: () => [peopleKeys.sent, peopleKeys.everyMember, keys.me],
  tables: (ids) =>
    ids.length === 0
      ? [tableKeys.all]
      : [tableKeys.lists, tableKeys.pins, tableKeys.imports, ...ids.flatMap(tableKeys.of)],
  // The rows it writes are said by the tables; the card of its import is read with it.
  copies: () => [copyKeys.all],
  guidance: () => [guidanceKeys.all, memoryKeys.everyContext],
  files: () => [fileKeys.all],
  pages: (ids) => (ids.length === 0 ? [pageKeys.all] : [pageKeys.list, ...ids.map(pageKeys.one)]),
  comments: (ids) => (ids.length === 0 ? [fileKeys.everyComment] : ids.map(fileKeys.comments)),
};

/** Reads again what is on screen of what changed; the rest is, the next time it is shown. */
export function readAgain(qc: QueryClient, changes: Changes = EVERYTHING): void {
  for (const [kind, ids] of Object.entries(changes) as [ChangeKind, string[]][])
    for (const queryKey of READ[kind](ids)) void qc.invalidateQueries({ queryKey });
}
