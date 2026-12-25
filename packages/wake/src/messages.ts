/** What a page and the program that listens for the phrase tell each other. */
import type { Sensitivity } from "./phrase";

export type Order =
  /** Loads the engine; the sound comes through `port`, at `rate`. */
  | { kind: "open"; rate: number; port: MessagePort }
  /** Nothing is listened to: the sound is dropped as it comes. */
  | { kind: "rest" }
  /** Says what the sounds of each thing said are. */
  | { kind: "learn" }
  /** The same, and whether the phrase was in it. */
  | { kind: "try"; lines: string[]; sensitivity: Sensitivity }
  /** Says only when the phrase was heard: nothing of what is said is looked at any other way. */
  | { kind: "watch"; lines: string[]; sensitivity: Sensitivity };

export type News =
  /** The engine is there; `model`: whose sounds it knows. */
  | { kind: "ready"; model: string }
  /** `old`: this browser cannot run the engine, and trying again changes nothing. */
  | { kind: "failed"; why: string; old?: boolean }
  | { kind: "talking"; now: boolean }
  | { kind: "said"; sounds: string; spotted: boolean }
  | { kind: "spotted"; line: number };
