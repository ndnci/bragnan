// @ts-check
// A long recording is written down piece by piece (ADR-0287): each piece is short enough for the model, ends where
// nobody speaks, and one that fails does not lose the others.

const RATE = 16_000;
/** No piece is longer: past half a minute, a model takes far more memory, or leaves sentences out. */
export const LONGEST = 24;
/** A pause is looked for from here on. */
const FROM = 14;
/** The sound is weighed in steps of this many seconds. */
const STEP = 0.05;
/** How many steps in a row make a pause. */
const PAUSE = 6;

/**
 * Where a sound is cut: in the quietest pause between `earliest` and `longest`.
 * @param {Float32Array} sound 16 kHz, one channel
 * @param {number} [longest] in seconds
 * @param {number} [earliest] in seconds
 * @returns {{ at: number, sound: Float32Array }[]} the pieces, `at`: the second each begins
 */
export function pieces(sound, longest = LONGEST, earliest = FROM) {
  const max = Math.floor(longest * RATE);
  const step = Math.floor(STEP * RATE);
  const from = Math.floor(earliest * RATE);
  /** @type {{ at: number, sound: Float32Array }[]} */
  const found = [];
  let begin = 0;
  while (sound.length - begin > max) {
    /** @type {number[]} */
    const loud = [];
    for (let i = begin + from; i + step <= begin + max; i += step) {
      let sum = 0;
      for (let j = i; j < i + step; j++) sum += (sound[j] ?? 0) ** 2;
      loud.push(sum);
    }
    let best = Infinity;
    let end = begin + max;
    for (let i = 0; i + PAUSE <= loud.length; i++) {
      const quiet = loud.slice(i, i + PAUSE).reduce((a, b) => a + b, 0);
      if (quiet >= best) continue;
      best = quiet;
      end = begin + from + (i + PAUSE / 2) * step;
    }
    found.push({ at: begin / RATE, sound: sound.subarray(begin, end) });
    begin = end;
  }
  found.push({ at: begin / RATE, sound: sound.subarray(begin) });
  return found;
}

/**
 * Writes a piece down; one that fails is tried once more in two halves.
 * @template T
 * @param {{ at: number, sound: Float32Array }} piece
 * @param {(piece: { at: number, sound: Float32Array }) => Promise<T>} write
 * @returns {Promise<T[]>}
 */
export async function written(piece, write) {
  try {
    return [await write(piece)];
  } catch (e) {
    const seconds = piece.sound.length / RATE;
    // Nothing to gain on a few seconds: it fails for another reason than its length.
    if (seconds < 8) throw e;
    /** @type {T[]} */
    const said = [];
    for (const half of pieces(piece.sound, seconds / 2 + 1, seconds / 2 - 1))
      said.push(await write({ at: piece.at + half.at, sound: half.sound }));
    return said;
  }
}
