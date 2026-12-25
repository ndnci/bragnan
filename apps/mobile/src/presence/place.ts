/** Where the sphere, its hologram and the words go on the home screen, in points from its corner. */
import type { Box } from "@bragnan/presence/projection";

export interface Screen {
  width: number;
  height: number;
  /** What the phone keeps at the top (the clock, the camera). */
  top: number;
  /** The composer, at the bottom. */
  composer: number;
}

export interface Places {
  orb: Box;
  /** Null where there is no room for it, as above an open keyboard. */
  hologram: Box | null;
  /** Where the greeting, or the conversation, starts. */
  words: number;
}

/** The hologram is drawn on a sheet of these proportions (packages/presence, pen.ts). */
const SHEET = 640 / 400;
/** Less room than this between the top and the composer: only the sphere stays. */
const TIGHT = 380;

const square = (middle: number, top: number, size: number): Box => ({
  left: middle - size / 2,
  top,
  width: size,
  height: size,
});

const roomOf = (s: Screen) => Math.max(0, s.height - s.top - s.composer);
/** Whether there is only room for the sphere, as above an open keyboard: nothing is projected. */
export const isTight = (s: Screen) => roomOf(s) < TIGHT;

/** While an answer is read: a small sphere at the start of a line of its own, all the rest for the words. */
export const ASIDE = { size: 44, edge: 16, line: 56 };

/**
 * `offering`: more than a greeting is under the sphere at rest, which leaves it the room. `reading`: there is
 * an answer to read, or a conversation that is always read that way (`small`), and `rtl` says which side the start of
 * a line is. `bare`: this arrangement has no sphere, and its place is empty.
 */
export function placesOf(
  s: Screen,
  talking: boolean,
  projecting: boolean,
  { offering = false, reading = false, small = false, bare = false, rtl = false } = {},
): Places {
  const middle = s.width / 2;
  const room = roomOf(s);
  if (bare) {
    const words = s.top + (talking ? ASIDE.line : Math.max(16, room * (offering ? 0.05 : 0.32)));
    return { orb: square(middle, s.top, 0), hologram: null, words };
  }
  if (talking && (reading || small)) {
    const from = ASIDE.edge + ASIDE.size / 2;
    const orb = square(rtl ? s.width - from : from, s.top + (ASIDE.line - ASIDE.size) / 2, ASIDE.size);
    return { orb, hologram: null, words: s.top + ASIDE.line };
  }
  if (!talking) {
    const size = Math.max(72, Math.min(s.width * 0.62, room * (offering ? 0.28 : 0.48), 340));
    // A little above the middle: the greeting is under it.
    const top = s.top + Math.max(8, (room - size) * (offering ? 0.04 : 0.42));
    return { orb: square(middle, top, size), hologram: null, words: top + size + Math.min(32, room * 0.05) };
  }
  if (!projecting || isTight(s)) {
    const size = isTight(s) ? 52 : 92;
    return { orb: square(middle, s.top + 8, size), hologram: null, words: s.top + size + 18 };
  }
  const height = Math.min(room * 0.27, (s.width - 40) / SHEET, 210);
  const hologram = {
    left: middle - (height * SHEET) / 2,
    top: s.top + 4,
    width: height * SHEET,
    height,
  };
  const size = 68;
  const top = hologram.top + height + 6;
  return { orb: square(middle, top, size), hologram, words: top + size + 10 };
}
