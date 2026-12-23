/** The light of the guide: what stays lit around a control, and where its words go. */

export interface Rect {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** Room between the place and the edge of the light (pixels). */
export const PADDING = 8;
const MARGIN = 12;
const GAP = 14;

/** The lit area around a place, kept inside the screen. */
export function spotlight(target: Rect, screen: { width: number; height: number }): Rect {
  const left = Math.max(target.left - PADDING, 4);
  const top = Math.max(target.top - PADDING, 4);
  const right = Math.min(target.left + target.width + PADDING, screen.width - 4);
  const bottom = Math.min(target.top + target.height + PADDING, screen.height - 4);
  return { left, top, width: Math.max(right - left, 0), height: Math.max(bottom - top, 0) };
}

/**
 * Where the words go: beside the light where there is the most room, preferring below then above,
 * never outside the screen. Without a light, in the middle.
 */
export function cardPosition(
  light: Rect | null,
  card: { width: number; height: number },
  screen: { width: number; height: number },
): { left: number; top: number } {
  const clamp = (v: number, size: number, max: number) =>
    Math.min(Math.max(v, MARGIN), Math.max(max - size - MARGIN, MARGIN));
  if (!light) return { left: (screen.width - card.width) / 2, top: (screen.height - card.height) / 2 };
  const centerX = light.left + light.width / 2 - card.width / 2;
  const centerY = light.top + light.height / 2 - card.height / 2;
  const sides = [
    {
      room: screen.height - (light.top + light.height) - card.height,
      left: centerX,
      top: light.top + light.height + GAP,
    },
    { room: light.top - card.height, left: centerX, top: light.top - GAP - card.height },
    {
      room: screen.width - (light.left + light.width) - card.width,
      left: light.left + light.width + GAP,
      top: centerY,
    },
    { room: light.left - card.width, left: light.left - GAP - card.width, top: centerY },
  ];
  const needed = GAP + MARGIN;
  const best = sides.find((s) => s.room >= needed) ?? sides.reduce((a, b) => (b.room > a.room ? b : a));
  return {
    left: clamp(best.left, card.width, screen.width),
    top: clamp(best.top, card.height, screen.height),
  };
}

/** The whole screen minus a rounded rectangle, for `clip-path`: clicks go through the hole too. */
export function holePath(light: Rect, screen: { width: number; height: number }, radius = 16): string {
  const r = Math.max(Math.min(radius, light.width / 2, light.height / 2), 0);
  const { left: x, top: y, width: w, height: h } = light;
  const n = (v: number) => v.toFixed(1);
  return (
    `M0 0H${n(screen.width)}V${n(screen.height)}H0Z` +
    `M${n(x + r)} ${n(y)}H${n(x + w - r)}A${n(r)} ${n(r)} 0 0 1 ${n(x + w)} ${n(y + r)}` +
    `V${n(y + h - r)}A${n(r)} ${n(r)} 0 0 1 ${n(x + w - r)} ${n(y + h)}` +
    `H${n(x + r)}A${n(r)} ${n(r)} 0 0 1 ${n(x)} ${n(y + h - r)}` +
    `V${n(y + r)}A${n(r)} ${n(r)} 0 0 1 ${n(x + r)} ${n(y)}Z`
  );
}
