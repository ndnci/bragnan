/**
 * The phone's own speech recognition, for the `system` voice. It is in the apps that are built, not in
 * Expo Go, where the person dictates with their keyboard.
 */
import { heard } from "@bragnan/client/speech";
import { requireOptionalNativeModule } from "expo";

type Module = typeof import("expo-speech-recognition").ExpoSpeechRecognitionModule;

/** Loading the package without its native half throws: that half is asked for first. */
const native: Module | null = requireOptionalNativeModule("ExpoSpeechRecognition")
  ? (require("expo-speech-recognition") as { ExpoSpeechRecognitionModule: Module })
      .ExpoSpeechRecognitionModule
  : null;

export const canRecognize = (): boolean => native?.isRecognitionAvailable() ?? false;

/** The phone stops by itself after a while: listening again is not worth it this quickly. */
const TOO_SOON_MS = 400;
const TOO_SOON_TIMES = 5;

const joined = (before: string, said: string) => heard([before, said]);

export interface Recognition {
  /** Stops listening, and gives what was said. */
  finish(): void;
  /** Stops, and gives nothing. */
  cancel(): void;
}

export interface Heard {
  onStart(): void;
  onWords(words: string): void;
  /** How loud it is, as a microphone's level (0 to 1). */
  onLevel(level: number): void;
  onEnd(words: string, failed: "denied" | "failed" | null): void;
}

/** Listens until it is told to stop or, with `pauses`, until the person is silent. */
export async function recognize(lang: string, pauses: boolean, on: Heard): Promise<Recognition | null> {
  const m = native;
  if (!m) return null;
  if (!(await m.requestPermissionsAsync()).granted) {
    on.onEnd("", "denied");
    return null;
  }
  // What was said before the phone stopped by itself, and since it listens again.
  let before = "";
  let said = "";
  let finishing = false;
  let over = false;
  let failed: "denied" | "failed" | null = null;
  let began = Date.now();
  let soon = 0;
  const go = () =>
    m.start({
      lang,
      interimResults: true,
      continuous: !pauses,
      addsPunctuation: true,
      volumeChangeEventOptions: { enabled: true, intervalMillis: 80 },
    });
  const leave = () => {
    over = true;
    subscriptions.forEach((s) => s.remove());
  };
  const subscriptions = [
    m.addListener("start", () => {
      began = Date.now();
      on.onStart();
    }),
    m.addListener("result", (e) => {
      const words = e.results[0]?.transcript ?? "";
      if (e.isFinal) {
        before = joined(before, words);
        said = "";
      } else said = words;
      on.onWords(joined(before, said));
    }),
    // From -2 to 10, where nothing is heard under 0; a loud voice is a level of about 0.2.
    m.addListener("volumechange", (e) => on.onLevel(Math.max(0, e.value) / 50)),
    m.addListener("error", (e) => {
      if (e.error === "not-allowed") failed = "denied";
      else if (!["no-speech", "speech-timeout", "aborted"].includes(e.error)) failed = "failed";
    }),
    m.addListener("end", () => {
      if (over) return;
      const words = joined(before, said);
      soon = Date.now() - began < TOO_SOON_MS ? soon + 1 : 0;
      // Phones stop after a silence or a minute, whatever they are asked: it goes on from there.
      if (!pauses && !finishing && !failed && soon < TOO_SOON_TIMES) {
        before = words;
        said = "";
        return go();
      }
      leave();
      on.onEnd(words, words ? null : failed);
    }),
  ];
  go();
  return {
    finish() {
      finishing = true;
      m.stop();
    },
    cancel() {
      if (over) return;
      leave();
      m.abort();
    },
  };
}
