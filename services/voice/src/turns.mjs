// @ts-check
// Gives what was said to who said it (ADR-0226).

/**
 * @typedef {{ from: number, to: number, voice: number }} Turn
 * @typedef {{ from: number, to: number, text: string, voice: number | null }} Said
 */

/**
 * The voice heard most between two moments; when nobody is heard there, the one nearest to them.
 * @param {Turn[]} turns @param {number} from @param {number} to
 * @returns {number | null}
 */
export function voiceAt(turns, from, to) {
  /** @type {Map<number, number>} */
  const heard = new Map();
  /** @type {number | null} */
  let nearest = null;
  let far = Infinity;
  for (const t of turns) {
    const shared = Math.min(to, t.to) - Math.max(from, t.from);
    if (shared > 0) heard.set(t.voice, (heard.get(t.voice) ?? 0) + shared);
    else if (-shared < far) {
      far = -shared;
      nearest = t.voice;
    }
  }
  let most = 0;
  for (const [voice, time] of heard) {
    if (time > most) {
      most = time;
      nearest = voice;
    }
  }
  return nearest;
}

/**
 * The pieces of a text with their voice, those that follow each other in one voice made one.
 * @param {{ start?: number, end?: number, text?: string }[]} pieces @param {Turn[]} turns
 * @returns {Said[]}
 */
export function whoSaid(pieces, turns) {
  /** @type {Said[]} */
  const said = [];
  for (const p of pieces) {
    const text = String(p.text ?? "").replace(/\s+/g, " ");
    if (!text.trim()) continue;
    const from = Number(p.start) || 0;
    const to = Math.max(from, Number(p.end) || 0);
    const voice = voiceAt(turns, from, to);
    const last = said.at(-1);
    // A piece keeps the space before its first word: the languages written without spaces have none.
    if (last && last.voice === voice) {
      last.to = to;
      last.text += text;
    } else {
      said.push({ from, to, text, voice });
    }
  }
  for (const s of said) s.text = s.text.replace(/\s+/g, " ").trim();
  return said;
}

/** The characters of a piece of text whose voice is looked for: a few words. */
export const PIECE = 40;
/** A silence this long ends a piece, in seconds. */
const SILENCE = 1;

/**
 * The words of a model that gives the moment of each of its tokens, a few at a time, never cut in the middle of one.
 * @param {string[]} tokens a word begins with a space, or with the mark some models write instead
 * @param {number[]} timestamps when each begins, in seconds
 * @param {number} length of the sound
 * @returns {{ start: number, end: number, text: string }[]}
 */
export function segmentsOf(tokens, timestamps, length) {
  /** @type {{ start: number, end: number, text: string }[]} */
  const found = [];
  tokens.forEach((token, i) => {
    const text = token.replaceAll("\u2581", " ");
    const at = Number(timestamps[i]) || 0;
    const last = found.at(-1);
    const word = text.startsWith(" ");
    if (last && !(word && (last.text.length >= PIECE || at - last.end > SILENCE))) {
      last.text += text;
      last.end = at;
    } else found.push({ start: at, end: at, text });
  });
  // The last word of a piece lasts until the next begins, or for a moment.
  found.forEach((s, i) => (s.end = Math.min(found[i + 1]?.start ?? length, s.end + SILENCE / 2)));
  return found;
}
