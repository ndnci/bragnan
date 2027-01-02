import { QueryClient, type QueryKey } from "@tanstack/react-query";
import { SAMPLE, type Samples } from "@bragnan/client/tileSamples";
import {
  automationKeys,
  bankKeys,
  billingKeys,
  calendarKeys,
  fileKeys,
  goalsKey,
  healthKeys,
  inboxKeys,
  memoryKeys,
  taskKeys,
  type FileQuery,
} from "@/lib/api";
import { homeKeys } from "@/lib/home";
import { keptKeys } from "@/lib/kept";
import { pageKeys } from "@/lib/pages";
import { threadKeys } from "@/lib/spaces";
import { tableKeys } from "@/lib/tables";
import { valueKeys } from "@/lib/values";

/** What each question to the server is answered in an example, by the beginning of its key. */
const ANSWERS: readonly [QueryKey, (s: Samples, rest: QueryKey) => unknown][] = [
  [valueKeys.page(SAMPLE), (s) => s.values],
  [pageKeys.habits(SAMPLE, SAMPLE), (s) => s.habits],
  [tableKeys.detail(SAMPLE), (s) => s.table],
  [["tables", "rows", SAMPLE], (s) => s.rows],
  [["tables", "summary", SAMPLE], (s) => s.summary],
  [calendarKeys.accounts, (s) => s.calendars],
  [["calendar", "events"], (s) => s.events],
  [taskKeys.labels, () => []],
  [["tasks", "list"], (s) => s.tasks],
  [inboxKeys.count, (s) => s.inbox],
  [inboxKeys.subjects, (s) => s.subjects],
  [inboxKeys.reminders, (s) => s.reminders],
  [[...automationKeys.all, "brief"], (s) => s.brief],
  [keptKeys.all, (s) => s.kept],
  [automationKeys.all, (s) => s.automations],
  [["runs", "recent"], (s) => s.requests],
  [["mail", "accounts", "unread"], (s) => s.mail],
  [memoryKeys.birthdays, (s) => s.birthdays],
  [goalsKey, (s) => s.goals],
  [billingKeys.everyUsage, (s) => s.usage],
  [billingKeys.budgets, (s) => s.budgets],
  [[...healthKeys.all, "overview"], (s) => s.health],
  [[...healthKeys.all, "days"], (s) => s.healthDays],
  [bankKeys.overview, (s) => s.bank],
  [["server", "use"], (s) => s.server],
  [["health"], (s) => s.checks],
  [threadKeys.list(SAMPLE), (s) => s.threads],
  [["currency-rates"], (s) => s.rates],
  [homeKeys.all, (s) => s.home],
  [["news"], (s) => s.news],
  [["weather"], (s) => s.weather],
  [["files", "folders"], (s) => s.folders],
  [[...fileKeys.all, "one"], (s, [id]) => s.files.find((f) => f.id === id)],
  [
    ["files", "list"],
    (s, [asked]) => {
      const { favorites, recent } = (asked ?? {}) as FileQuery;
      if (favorites) return { ...s.listing, files: [], folders: [] };
      return recent ? { ...s.listing, folders: [] } : s.listing;
    },
  ],
];

export function sampleOf(samples: Samples, key: QueryKey): unknown {
  const found = ANSWERS.find(([begins]) => begins.every((part, i) => key[i] === part));
  return found?.[1](samples, key.slice(found[0].length));
}

/** Answers what the widgets ask with the examples, and never the server: nothing of an example is read from it, nor sent to it.
 *  What is not an example (who is signed in) is what this browser already knows. */
export function sampleClient(samples: Samples, around: QueryClient): QueryClient {
  const client = new QueryClient();
  const usual = client.defaultQueryOptions.bind(client) as (options: { queryKey: QueryKey }) => object;
  const sampled = (options: { queryKey: QueryKey }) => ({
    ...usual(options),
    queryFn: () => new Promise(() => {}),
    initialData: sampleOf(samples, options.queryKey) ?? around.getQueryData(options.queryKey),
    staleTime: Infinity,
    refetchInterval: false,
    retry: false,
  });
  client.defaultQueryOptions = sampled as unknown as typeof client.defaultQueryOptions;
  // Never done: what is tried in an example stays as it was typed.
  client.defaultMutationOptions = ((options: object) => ({
    ...options,
    mutationFn: () => new Promise(() => {}),
  })) as typeof client.defaultMutationOptions;
  return client;
}
