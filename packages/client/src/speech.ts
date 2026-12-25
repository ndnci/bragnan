/** An answer read aloud, in pieces. Pure functions, for the web and the phone. */

/** Longest piece sent to be spoken at once: short pieces start sooner and can be stopped. */
export const CHUNK_CHARS = 280;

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

/**
 * Writings that put no space between words (Thai, Japanese, Chinese), and their signs. By range, which every
 * JavaScript engine reads, that of the phone app too.
 */
const TIGHT = /[\u0e00-\u0e7f\u3000-\u30ff\u3400-\u9fff\uf900-\ufaff\uff00-\uffef]/;
const CLOSING = /^[.,!?;:…)\]»”%]/;

/**
 * What a recognition heard, piece after piece, as one text. Some give each piece with the space before it, Safari
 * without: "two adults" then "And for lunch" are never written "two adultsAnd for lunch".
 */
export function heard(pieces: readonly string[]): string {
  let out = "";
  for (const piece of pieces) {
    const words = piece.trim();
    if (!words) continue;
    const tight = !out || CLOSING.test(words) || (TIGHT.test(out.slice(-1)) && TIGHT.test(words[0] ?? ""));
    out += tight ? words : ` ${words}`;
  }
  return out;
}
