/**
 * The phrase that wakes Bragnan. The engine does not read it: it looks for the sounds it heard when the
 * person said it, one line of sounds per way of saying it.
 */

/** What is said when nobody chose another phrase. */
export const USUAL_PHRASE = "Ok Bragnan";

export const PHRASE_LETTERS = { min: 4, max: 40 } as const;
/** Fewer sounds than this are in half of what people say all day. */
export const MIN_SOUNDS = 4;
export const MAX_SOUNDS = 24;
/** Ways of saying the phrase that are kept: the most recent ones. */
export const MAX_LINES = 8;

export type Sensitivity = "low" | "normal" | "high";
export const SENSITIVITIES: readonly Sensitivity[] = ["low", "normal", "high"];

/** Measured in docs/operations/evaluation.md. `threshold`: how sure the engine is; `boost`: how much it leans to it. */
export const LEVELS: Record<Sensitivity, { threshold: number; boost: number }> = {
  low: { threshold: 0.25, boost: 1 },
  normal: { threshold: 0.15, boost: 1.5 },
  high: { threshold: 0.1, boost: 2 },
};

export type PhraseProblem = "short" | "long" | "characters";

/** What is wrong with a typed phrase, or `null`. */
export function phraseProblem(phrase: string): PhraseProblem | null {
  const words = phrase.trim();
  const letters = [...words].filter((c) => /[\p{L}\p{M}\p{N}]/u.test(c)).length;
  if (letters < PHRASE_LETTERS.min) return "short";
  if ([...words].length > PHRASE_LETTERS.max) return "long";
  return /^[\p{L}\p{M}\p{N}\p{Zs}'’.,!?-]+$/u.test(words) ? null : "characters";
}

/** The sounds of a line, or `null` when it is not one: `:`, `#`, `@` and `/` are orders to the engine. */
export function soundsOf(line: string): string[] | null {
  const sounds = line.trim().split(/\s+/);
  if (sounds.length < MIN_SOUNDS || sounds.length > MAX_SOUNDS) return null;
  return sounds.every((s) => /^[^\s:#@/]{1,8}$/u.test(s)) ? sounds : null;
}

/** What the engine is given: each line with its own name, to know which one it heard. */
export function keywordsOf(lines: readonly string[], sensitivity: Sensitivity): string {
  const { threshold, boost } = LEVELS[sensitivity];
  return lines
    .map((line, i) => {
      const sounds = soundsOf(line);
      return sounds && `${sounds.join(" ")} :${boost} #${threshold} @L${i}`;
    })
    .filter(Boolean)
    .join("\n");
}
