/**
 * From the microphone to the bars of the voice pill. The bars only ever show what was measured:
 * silence is a flat line, and nothing moves by itself. Pure functions, so they can be tested.
 */

/** Under this level (0 to 1) there is no speech: a room's noise, or nothing. */
export const SILENCE_LEVEL = 0.02;
/** A voice close to the microphone. */
const LOUD_LEVEL = 0.18;
/** Where speech is, in hertz. */
const LOWEST = 90;
const HIGHEST = 5000;

/** How loud a level sounds, 0 (silence, exactly) to 1. Quiet voices still show. */
export function loudness(level: number): number {
  const x = (level - SILENCE_LEVEL) / (LOUD_LEVEL - SILENCE_LEVEL);
  return Math.min(1, Math.max(0, x)) ** 0.6;
}

/** Energy (0 to 1) in each band of the voice, low to high, from an analyser's byte spectrum. */
export function voiceBands(spectrum: ArrayLike<number>, hertzPerBin: number, out: Float32Array): void {
  const ratio = HIGHEST / LOWEST;
  for (let b = 0; b < out.length; b++) {
    const from = Math.floor((LOWEST * ratio ** (b / out.length)) / hertzPerBin);
    const to = Math.max(from + 1, Math.ceil((LOWEST * ratio ** ((b + 1) / out.length)) / hertzPerBin));
    let peak = 0;
    for (let i = from; i < to && i < spectrum.length; i++) peak = Math.max(peak, spectrum[i] ?? 0);
    out[b] = peak / 255;
  }
}

/** The height (0 to 1) of bar `i` of `count`: low sounds in the middle, high ones at the ends. */
export function barHeight(i: number, count: number, loud: number, bands: ArrayLike<number>): number {
  const middle = (count - 1) / 2;
  const away = middle === 0 ? 0 : Math.abs(i - middle) / middle;
  const band = bands[Math.min(bands.length - 1, Math.floor(away * bands.length))] ?? 0;
  return loud * (0.25 + 0.75 * band) * (1 - 0.5 * away);
}

/** Moves a bar towards its height over `ms`: up quickly, down gently, then exactly there. */
export function glide(current: number, target: number, ms: number): number {
  const time = target > current ? 40 : 140;
  const next = target + (current - target) * Math.exp(-Math.max(0, ms) / time);
  return Math.abs(next - target) < 0.005 ? target : next;
}

/** Time spent listening, as `0:07` or `1:23`. */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}
