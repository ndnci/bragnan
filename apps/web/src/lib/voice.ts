// Sample text in other languages, on purpose. cspell:ignore amelie amélie aurélie español federica français italiano katja mujer paulina zira
/**
 * Voice helpers (VO-001): what is read aloud, in which pieces, and with which voice or recording
 * format. Pure functions, so they can be tested without a browser.
 */

/** Longest piece sent to be spoken at once: short pieces start sooner and can be stopped. */
export const CHUNK_CHARS = 280;

/**
 * The text of an answer as it should be heard: no Markdown marks, links read by their text,
 * code blocks left out (with a word saying so).
 */
export function speechText(markdown: string, codeOmitted = "(code)"): string {
  return markdown
    .replace(/```[\s\S]*?```/g, ` ${codeOmitted} `)
    .replace(/`([^`]*)`/g, "$1")
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/^\s{0,3}#{1,6}\s+/gm, "")
    .replace(/^\s{0,3}>\s?/gm, "")
    .replace(/^\s*[-*+]\s+/gm, "")
    .replace(/^\s*\|?[-:| ]+\|?\s*$/gm, "")
    .replace(/\|/g, ", ")
    .replace(/(\*\*|__|\*|_|~~)(\S[^*_~]*?\S|\S)\1/g, "$2")
    .replace(/https?:\/\/\S+/g, "")
    .replace(/[ \t]+/g, " ")
    .replace(/ *\n */g, "\n")
    .replace(/\n{2,}/g, "\n")
    .trim();
}

/** Splits text into pieces of at most `max` characters, at sentence ends when possible. */
export function chunkText(text: string, max = CHUNK_CHARS): string[] {
  const sentences = text
    .split(/(?<=[.!?…;:])\s+|\n+/)
    .map((s) => s.trim())
    .filter(Boolean);
  const out: string[] = [];
  let current = "";
  const push = (s: string) => {
    if (s) out.push(s);
  };
  for (const sentence of sentences) {
    if (sentence.length > max) {
      push(current);
      current = "";
      // A very long sentence: cut at spaces.
      let rest = sentence;
      while (rest.length > max) {
        const cut = rest.lastIndexOf(" ", max);
        const at = cut > max / 2 ? cut : max;
        push(rest.slice(0, at).trim());
        rest = rest.slice(at).trim();
      }
      current = rest;
    } else if (current && current.length + 1 + sentence.length > max) {
      push(current);
      current = sentence;
    } else {
      current = current ? `${current} ${sentence}` : sentence;
    }
  }
  push(current);
  return out;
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
