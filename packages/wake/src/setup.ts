/**
 * Choosing a phrase by saying it. Three times to learn how this person says it, three times in a row to
 * prove that it is heard, then something else for a while to prove that nothing else is taken for it.
 * Pure: the web and the phone give it what the engine heard.
 */
import { MAX_LINES, soundsOf } from "./phrase";

export const LEARN_TIMES = 3;
export const TRY_TIMES = 3;
export const OTHER_MS = 20_000;
/** After this many times that were not heard, another phrase is the better advice. */
const MISSES_BEFORE_ADVICE = 5;

export type Step = "learn" | "try" | "other" | "done";
/** What to tell the person about what just happened. */
export type Note =
  /** Too few sounds were heard to look for them. */
  | "unclear"
  /** It was not heard: this way of saying it is learned too, and the count starts again. */
  | "missed"
  /** Missed too often: another phrase would work better. */
  | "hard"
  /** Something else was taken for the phrase. */
  | "confused"
  /** Nobody spoke while something else was asked for. */
  | "silent";

export interface Setup {
  step: Step;
  /** The ways of saying it, as the engine hears them. */
  lines: string[];
  /** How many times it went well in this step. */
  count: number;
  misses: number;
  /** Something was said during the last step. */
  spoke: boolean;
  note: Note | null;
}

export type Heard =
  /** One thing was said: its sounds, and whether the phrase was recognised in it. */
  | { kind: "said"; sounds: string; spotted: boolean }
  /** The phrase was recognised, by the line of this index. */
  | { kind: "spotted"; line: number }
  /** The time to say something else is over. */
  | { kind: "over" };

export const START: Setup = { step: "learn", lines: [], count: 0, misses: 0, spoke: false, note: null };

function withLine(lines: string[], sounds: string): string[] {
  const known = soundsOf(sounds)?.join(" ");
  if (!known || lines.includes(known)) return lines;
  return [...lines, known].slice(-MAX_LINES);
}

export function advance(s: Setup, heard: Heard): Setup {
  if (s.step === "learn") {
    if (heard.kind !== "said") return s;
    if (!soundsOf(heard.sounds)) return { ...s, note: "unclear" };
    const count = s.count + 1;
    const lines = withLine(s.lines, heard.sounds);
    return count < LEARN_TIMES
      ? { ...s, lines, count, note: null }
      : { ...s, lines, count: 0, step: "try", note: null };
  }
  if (s.step === "try") {
    if (heard.kind !== "said") return s;
    if (heard.spotted) {
      const count = s.count + 1;
      return count < TRY_TIMES
        ? { ...s, count, note: null }
        : { ...s, count: 0, step: "other", spoke: false, note: null };
    }
    const misses = s.misses + 1;
    return {
      ...s,
      lines: withLine(s.lines, heard.sounds),
      count: 0,
      misses,
      note: misses >= MISSES_BEFORE_ADVICE ? "hard" : "missed",
    };
  }
  if (s.step === "other") {
    if (heard.kind === "said") return { ...s, spoke: true };
    if (heard.kind === "over")
      return s.spoke ? { ...s, step: "done", note: null } : { ...s, note: "silent" };
    // The way of saying it that something else sounds like is given up; what is left is proved again.
    const lines = s.lines.filter((_, i) => i !== heard.line);
    return { ...s, lines, count: 0, step: lines.length > 0 ? "try" : "learn", note: "confused" };
  }
  return s;
}
