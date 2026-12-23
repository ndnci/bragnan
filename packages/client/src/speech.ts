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
