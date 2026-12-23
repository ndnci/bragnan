import { readFileSync } from "node:fs";
import { join } from "node:path";

/**
 * The end-to-end story in three parts (ADR-0131). The story is one file, told in order on one instance;
 * CI runs it on three runners, each with an instance of its own and a part of the story, chosen by
 * `E2E_PART`. Without it, `scripts/e2e.sh` tells the whole story, as before.
 *
 * Nothing is written in the story itself: a part is what lies between two stories named here, so a
 * new story belongs to the part it is written in, and runs once. A story that needs what an earlier
 * part leaves behind is listed below with the reason, or it will fail in CI and pass on a workstation.
 */
export const PARTS = 3;

/** The beginning every part needs: an administrator, the first-visit tour closed, and a model. */
const EVERYWHERE = [
  "first run: setup link creates the administrator",
  "setup assistant: simple steps, a model recommendation, advanced mode, then the guide",
  "presence screen: sphere, status, composer, guide",
  "models: add a provider, test it and pick its model",
];

/** The first story of the second part, then of the third. */
const STARTS = [
  "automations: a scheduled request by hand, with its preview, a manual run and a webhook secret",
  "health: checks with their status, a guided action and a redacted diagnostics download",
];

/** Stories that run elsewhere than in the part they are written in. */
const ELSEWHERE: Record<string, number[]> = {
  // "search: Ctrl K finds…" (second part) looks for the memory and the request these two leave.
  "memory: remember, recall, documents, topics, graph, people and private mode": [1, 2],
  "history: reopen a past request from the composer and move it to another topic": [1, 2],
  // It follows the run of "tools: a sensitive action waits for approval…".
  "activity: find a past run, follow its map and timeline, inspect a step": [1],
  // It shows the cost of the run that "budgets: model order, a price…" gave a price to.
  "stats: totals, day by day with a table view, breakdowns, everyone and a CSV export": [1],
};

/** The titles of the stories of a test file, in the order they are told. */
export function titles(source: string): string[] {
  return [...source.matchAll(/^test\(\s*"((?:[^"\\]|\\.)*)"/gm)].map(
    (m) => JSON.parse(`"${m[1]}"`) as string,
  );
}

/** Each story with the parts that tell it. Throws when a story named above is no longer in the file. */
export function partsOf(source: string): Map<string, number[]> {
  const all = titles(source);
  for (const named of [...EVERYWHERE, ...STARTS, ...Object.keys(ELSEWHERE)]) {
    if (!all.includes(named)) throw new Error(`e2e/parts.ts names a story that is not in the file: ${named}`);
  }
  const everywhere = Array.from({ length: PARTS }, (_, i) => i + 1);
  const parts = new Map<string, number[]>();
  let part = 1;
  for (const title of all) {
    if (parts.has(title)) throw new Error(`two stories have the same title: ${title}`);
    // A story is left out by the end of its title: one title must not end with another.
    const other = all.find((t) => t !== title && t.endsWith(` ${title}`));
    if (other) throw new Error(`the title of a story ends with the title of another: ${other}`);
    const start = STARTS.indexOf(title);
    if (start >= 0) part = start + 2;
    parts.set(title, EVERYWHERE.includes(title) ? everywhere : (ELSEWHERE[title] ?? [part]));
  }
  return parts;
}

/** What Playwright leaves out to tell one part (`grepInvert`); nothing when no part is asked for. */
export function leftOut(part: string | undefined, source?: string): RegExp[] | undefined {
  if (!part) return undefined;
  const wanted = Number(part);
  if (!Number.isInteger(wanted) || wanted < 1 || wanted > PARTS) {
    throw new Error(`E2E_PART is ${part}: it goes from 1 to ${PARTS}`);
  }
  const story = source ?? readFileSync(join(__dirname, "presence.spec.ts"), "utf8");
  return [...partsOf(story)]
    .filter(([, told]) => !told.includes(wanted))
    .map(([title]) => new RegExp(` ${title.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`));
}
