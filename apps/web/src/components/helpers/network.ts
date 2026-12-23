/** Where the helpers stand around their request, in hundredths of the box, ring after ring. */
export interface Place {
  x: number;
  y: number;
}

/** How many fit on each ring, from the middle. */
const RINGS = [10, 20, 30];
/** How far each ring is, as a part of the half of the box, by the number of rings. */
const REACH = [[0.68], [0.48, 0.86], [0.38, 0.65, 0.92]];

export function network(count: number): { places: Place[]; rings: number } {
  const sizes: number[] = [];
  let left = count;
  while (left > 0) {
    // Past the last ring, each takes its part of what is left.
    const size = Math.min(left, RINGS[sizes.length] ?? left);
    sizes.push(size);
    left -= size;
  }
  const rings = sizes.length;
  const reach = REACH[rings - 1] ?? sizes.map((_, i) => 0.3 + (0.62 * i) / Math.max(1, rings - 1));
  const places = sizes.flatMap((size, ring) =>
    Array.from({ length: size }, (_, i) => {
      // The first at the top; every other ring turned by half a place, so that threads go between.
      const angle = -Math.PI / 2 + ((i + (ring % 2) / 2) * 2 * Math.PI) / size;
      const r = reach[ring]! * 50;
      return { x: 50 + r * Math.cos(angle), y: 50 + r * Math.sin(angle) };
    }),
  );
  return { places, rings };
}
