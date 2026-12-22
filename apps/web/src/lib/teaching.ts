import type { Teaching, TeachingExample } from "./api";

export const isBusy = (t: Pick<Teaching, "status">) => ["writing", "sending", "training"].includes(t.status);

/** What the server accepts (crates/agent/src/teaching/mod.rs). */
export const EXAMPLES = { min: 10, usual: 50, max: 500 } as const;
export const TASK_LENGTH = 4000;
export const TEXT_LENGTH = 8000;
export const LIMIT_USD = { min: 4, usual: 10, max: 10_000 } as const;

export const dollars = (micros: number) => micros / 1_000_000;

/** The kept examples, one per line, as most training tools read them. */
export function asLines(task: string, examples: readonly TeachingExample[]): string {
  return examples
    .filter((e) => e.kept)
    .map((e) =>
      JSON.stringify({
        messages: [
          { role: "system", content: task },
          { role: "user", content: e.question },
          { role: "assistant", content: e.answer },
        ],
      }),
    )
    .map((line) => `${line}\n`)
    .join("");
}

/** The examples that have these words, in the question or the answer. */
export function searched(examples: readonly TeachingExample[], search: string): TeachingExample[] {
  const words = search.toLocaleLowerCase().split(/\s+/).filter(Boolean);
  return examples.filter((e) => {
    const text = `${e.question}\n${e.answer}`.toLocaleLowerCase();
    return words.every((w) => text.includes(w));
  });
}
