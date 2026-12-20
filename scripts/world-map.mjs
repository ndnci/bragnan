// Writes packages/client/src/world.json again: the countries an answer draws on a map (ADR-0093),
// as shapes of 1000 by 440 already projected, so that no client needs a map library nor asks a
// tile server what people look at. Run it when Natural Earth changes: node scripts/world-map.mjs
//
// Shapes: Natural Earth (public domain), through world-atlas (ISC). Codes: i18n-iso-countries (MIT).
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const ATLAS = "https://cdn.jsdelivr.net/npm/world-atlas@2.0.2";
const CODES = "https://cdn.jsdelivr.net/npm/i18n-iso-countries@7.14.0/codes.json";
/** Natural Earth has no number for it, and everybody uses this code. */
const UNNUMBERED = { Kosovo: "XK" };

const read = async (url) => {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  return response.json();
};
const [coarse, fine, codes] = await Promise.all([
  read(`${ATLAS}/countries-110m.json`),
  read(`${ATLAS}/countries-50m.json`),
  read(CODES),
]);
const alpha2 = new Map(codes.map(([two, , number]) => [number, two]));
const known = new Set(JSON.parse(readFileSync(join(root, "packages/reference/countries.json"), "utf8")));
known.add("XK");

// The same projection as `project` in packages/client/src/map.ts, which puts the points on it.
const { project } = await import(join(root, "packages/client/src/map.ts"));

/** The lines of a TopoJSON file, as longitudes and latitudes. */
function arcsOf({ arcs, transform: { scale, translate } }) {
  return arcs.map((arc) => {
    let [x, y] = [0, 0];
    return arc.map(([dx, dy]) => {
      x += dx;
      y += dy;
      return [x * scale[0] + translate[0], y * scale[1] + translate[1]];
    });
  });
}
function countries(topology) {
  const arcs = arcsOf(topology);
  const ring = (ids) =>
    ids.flatMap((id, i) => {
      const line = id < 0 ? arcs[~id].toReversed() : arcs[id];
      return i === 0 ? line : line.slice(1);
    });
  return topology.objects.countries.geometries.flatMap((g) => {
    const code = alpha2.get(g.id) ?? UNNUMBERED[g.properties.name];
    if (!code || !known.has(code) || code === "AQ") return [];
    const polygons = g.type === "Polygon" ? [g.arcs] : g.arcs;
    return [[code, polygons.map((rings) => rings.map(ring))]];
  });
}
const area = (points) =>
  Math.abs(
    points.reduce((sum, [x, y], i) => {
      const [nx, ny] = points[(i + 1) % points.length];
      return sum + x * ny - nx * y;
    }, 0) / 2,
  );

const shapes = {};
for (const [code, polygons] of countries(coarse)) {
  const path = polygons
    .flat()
    .map((ring) => {
      let last = "";
      const points = ring
        .map(([lng, lat]) => project(lat, lng).map((v) => Math.round(v * 10) / 10))
        .map((p) => p.join(" "))
        .filter((p) => p !== last && ((last = p), true));
      return points.length > 3 ? `M${points.slice(0, -1).join("L")}Z` : "";
    })
    .join("");
  if (path) shapes[code] = (shapes[code] ?? "") + path;
}
/** Too small to have a shape at this size: where they are. */
const dots = {};
for (const [code, polygons] of countries(fine)) {
  if (shapes[code]) continue;
  const largest = polygons.map(([outer]) => outer.map(([lng, lat]) => project(lat, lng)));
  largest.sort((a, b) => area(b) - area(a));
  const points = largest[0];
  dots[code] = [0, 1].map(
    (axis) => Math.round((points.reduce((sum, p) => sum + p[axis], 0) / points.length) * 10) / 10,
  );
}
const sorted = (o) => Object.fromEntries(Object.entries(o).sort(([a], [b]) => (a < b ? -1 : 1)));
const out = { shapes: sorted(shapes), dots: sorted(dots) };
writeFileSync(join(root, "packages/client/src/world.json"), `${JSON.stringify(out)}\n`);
console.log(`${Object.keys(shapes).length} countries drawn, ${Object.keys(dots).length} as a dot`);
