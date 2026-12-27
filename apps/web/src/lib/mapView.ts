/** Where a map of steps opens, and how the wheel moves along it. */

interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}
interface View {
  x: number;
  y: number;
  zoom: number;
}
interface Room {
  width: number;
  height: number;
}

/** Around what is shown. */
const EDGE = 24;
/** Smaller than this, the words of a step are not read. */
export const READABLE = 0.75;
/** The size steps are shown at when all of them do not fit. */
const NEAR = 0.95;

/** Everything when it can be read, in the middle; otherwise `first`, at the start of the thread. */
export function openingView(boxes: readonly Box[], first: Box | undefined, room: Room): View {
  if (!boxes.length || !first) return { x: 0, y: 0, zoom: 1 };
  const left = Math.min(...boxes.map((b) => b.x));
  const top = Math.min(...boxes.map((b) => b.y));
  const width = Math.max(...boxes.map((b) => b.x + b.width)) - left;
  const height = Math.max(...boxes.map((b) => b.y + b.height)) - top;
  const fit = Math.min(1, (room.width - 2 * EDGE) / width, (room.height - 2 * EDGE) / height);
  if (fit >= READABLE)
    return {
      zoom: fit,
      x: (room.width - width * fit) / 2 - left * fit,
      y: (room.height - height * fit) / 2 - top * fit,
    };
  const place = (start: number, length: number, at: number, own: number, space: number) => {
    // A side that fits is in the middle; along the other one, the step has its neighbours before it.
    if (length * NEAR <= space - 2 * EDGE) return (space - length * NEAR) / 2 - start * NEAR;
    const wanted = at === start ? EDGE - at * NEAR : (space - own * NEAR) / 2 - at * NEAR;
    const last = space - EDGE - (start + length) * NEAR;
    return Math.min(EDGE - start * NEAR, Math.max(last, wanted));
  };
  return {
    zoom: NEAR,
    x: place(left, width, first.x, first.width, room.width),
    y: place(top, height, first.y, first.height, room.height),
  };
}

/** The `x` of the view once the wheel has turned by `by` along a thread `width` long; the same at its ends. */
export function slide(view: View, by: number, width: number, room: number): number {
  const most = EDGE;
  const least = Math.min(most, room - EDGE - width * view.zoom);
  const x = Math.min(most, Math.max(least, view.x - by));
  // Everything is seen, or it was moved past an end by hand: the wheel does not bring it back by itself.
  if (width * view.zoom <= room - 2 * EDGE) return view.x;
  return (by > 0 && x > view.x) || (by < 0 && x < view.x) ? view.x : x;
}
