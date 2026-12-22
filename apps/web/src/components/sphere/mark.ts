import * as THREE from "three";
import { SVGLoader } from "three/examples/jsm/loaders/SVGLoader.js";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import type { Private } from "@/lib/requestLimits";

/** The strokes of `PrivateIcon` ("spy" and "ghost-2" of Tabler Icons, MIT), on their grid of 24. */
const STROKES: Record<Private, readonly string[]> = {
  with_memory: [
    "M3 11h18",
    "M5 11v-4a3 3 0 0 1 3 -3h8a3 3 0 0 1 3 3v4",
    "M4 17a3 3 0 1 0 6 0a3 3 0 1 0 -6 0",
    "M14 17a3 3 0 1 0 6 0a3 3 0 1 0 -6 0",
    "M10 17h4",
  ],
  blank: [
    "M10 9h.01",
    "M14 9h.01",
    "M12 3a7 7 0 0 1 7 7v1l1 0a2 2 0 1 1 0 4l-1 0v3l2 3h-10a6 6 0 0 1 -6 -5.775l0 -.226l-1 0a2 2 0 0 1 0 -4l1 0v-1a7 7 0 0 1 7 -7l0 .001",
    "M11 14h2a1 1 0 0 0 -2 0",
  ],
};

/** How wide the icon is, for a sphere of radius 1. */
const WIDTH = 1.24;
/** It lies on a smaller ball inside the sphere, bent like it. */
const DEPTH = 0.9;
const THICKNESS = 0.043;

/** A point of the grid, on the ball inside. */
export function inside(x: number, y: number): [number, number, number] {
  const u = ((x - 12) / 24) * WIDTH;
  const v = ((12 - y) / 24) * WIDTH;
  return [u, v, Math.sqrt(Math.max(0, DEPTH * DEPTH - u * u - v * v))];
}

/** The icon of a private request in relief: each stroke is a round bar with round ends. */
export function markGeometry(how: Private): THREE.BufferGeometry {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg">${STROKES[how].map((d) => `<path d="${d}"/>`).join("")}</svg>`;
  const parts: THREE.BufferGeometry[] = [];
  const ball = (at: THREE.Vector3, size: number) =>
    parts.push(new THREE.SphereGeometry(size, 14, 10).translate(at.x, at.y, at.z));
  for (const shape of new SVGLoader().parse(svg).paths) {
    for (const stroke of shape.subPaths) {
      const length = stroke.getLength();
      const points = stroke
        .getSpacedPoints(Math.max(1, Math.ceil(length / 0.3)))
        .map((p) => new THREE.Vector3(...inside(p.x, p.y)));
      // A dot is a stroke with no length: the eyes.
      if (length < 0.1) {
        ball(points[0]!, THICKNESS * 1.5);
        continue;
      }
      const closed = points[0]!.distanceTo(points.at(-1)!) < 0.01;
      if (closed) points.pop();
      const line = new THREE.CatmullRomCurve3(points, closed, "centripetal");
      parts.push(new THREE.TubeGeometry(line, points.length * 2, THICKNESS, 10, closed));
      if (!closed) for (const end of [points[0]!, points.at(-1)!]) ball(end, THICKNESS);
    }
  }
  const whole = mergeGeometries(parts);
  for (const part of parts) part.dispose();
  return whole;
}
