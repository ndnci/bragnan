// Sample text in other languages, on purpose. cspell:ignore amelie amélie aurélie español federica français italiano katja mujer paulina zira
import { spokenText } from "@bragnan/client";

/**
 * Voice helpers (VO-001): what is read aloud, in which pieces, and with which voice or recording
 * format. Pure functions, so they can be tested without a browser.
 */

/**
 * The text of an answer as it should be heard: no Markdown marks, links read by their text, code
 * blocks left out (with a word saying so). The phone says it the same way.
 */
export async function speechText(markdown: string, codeOmitted = "(code)"): Promise<string> {
  // What draws an answer knows what it says; only an answer that has such a thing needs it.
  const said = markdown.includes("view:") ? (await import("@bragnan/client/views")).spokenCode : undefined;
  return spokenText(markdown, codeOmitted, said);
}

/** A recording format the browser can produce, in the order the server prefers. */
export function recorderMime(isSupported: (mime: string) => boolean): string | null {
  for (const mime of ["audio/webm;codecs=opus", "audio/ogg;codecs=opus", "audio/webm", "audio/mp4"]) {
    if (isSupported(mime)) return mime;
  }
  return null;
}

export interface VoiceLike {
  name: string;
  lang: string;
  default?: boolean;
}

/** Names that are usually female voices, for the default choice (browsers do not say). */
const FEMALE =
  /female|woman|femme|frau|mujer|donna|amélie|amelie|audrey|aurélie|marie|julie|hortense|samantha|victoria|zira|susan|karen|moira|tessa|fiona|anna|helena|katja|petra|monica|mónica|paulina|lucia|elsa|alice|federica|paola|google (us )?english|google français|google deutsch|google español|google italiano/i;

/**
 * The browser voice to use: the one chosen by name, else one of the language, a female one first.
 */
export function pickSystemVoice<V extends VoiceLike>(
  voices: V[],
  lang: string,
  chosen?: string | null,
): V | null {
  if (chosen) {
    const c = voices.find((v) => v.name === chosen);
    if (c) return c;
  }
  const base = lang.toLowerCase().split(/[-_]/)[0] ?? "";
  const ofLang = voices.filter((v) => v.lang.toLowerCase().replace("_", "-").startsWith(base));
  return ofLang.find((v) => FEMALE.test(v.name)) ?? ofLang.find((v) => v.default) ?? ofLang[0] ?? null;
}

/** Root-mean-square level of an audio frame (0 to 1), to notice speech and silence. */
export function level(samples: ArrayLike<number>): number {
  if (samples.length === 0) return 0;
  let sum = 0;
  for (let i = 0; i < samples.length; i++) {
    const v = ((samples[i] ?? 128) - 128) / 128;
    sum += v * v;
  }
  return Math.sqrt(sum / samples.length);
}
