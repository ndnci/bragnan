// The files of the pictures: folders, and a file of each kind people keep, made here so that none of them is in the repository.
// They are not in the recording of the static demo, which has documents of its own in every language (lived.ts).

import type { Browser } from "@playwright/test";
import { documentText } from "../../../packages/demo/src/words";
import { FOLDERS } from "./history";

/** One file: its name and what it holds. */
type Made = [name: string, content: Buffer];
export type Shelf = { name: string; favorite?: boolean; files: Made[] };

type Point = [x: number, y: number, z: number];
/** What is drawn in one colour: its corners, three for each face. */
type Part = { colour: Point; corners: Point[] };

/** Two faces for the four corners of a side. */
const side = (a: Point, b: Point, c: Point, d: Point): Point[] => [a, b, c, a, c, d];

function box([x, y, z]: Point, [X, Y, Z]: Point): Point[] {
  return [
    ...side([x, y, Z], [X, y, Z], [X, Y, Z], [x, Y, Z]),
    ...side([X, y, z], [x, y, z], [x, Y, z], [X, Y, z]),
    ...side([X, y, Z], [X, y, z], [X, Y, z], [X, Y, Z]),
    ...side([x, y, z], [x, y, Z], [x, Y, Z], [x, Y, z]),
    ...side([x, Y, Z], [X, Y, Z], [X, Y, z], [x, Y, z]),
    ...side([x, y, z], [X, y, z], [X, y, Z], [x, y, Z]),
  ];
}

/** A round thing that goes from one width to another: a trunk, a tree. */
function cone([x, y, z]: Point, height: number, low: number, high: number): Point[] {
  const at = (i: number, r: number, h: number): Point => {
    const turn = (i / 24) * 2 * Math.PI;
    return [x + Math.cos(turn) * r, y + h, z - Math.sin(turn) * r];
  };
  return Array.from({ length: 24 }, (_, i) => [
    ...side(at(i, low, 0), at(i + 1, low, 0), at(i + 1, high, height), at(i, high, height)),
    ...[at(i + 1, low, 0), at(i, low, 0), [x, y, z] as Point],
  ]).flat();
}

/** A garden shed on its grass, between two trees, in metres. */
function shed(): Part[] {
  const [w, h, d, top] = [1.3, 1.9, 1, 2.6];
  const roof = (s: 1 | -1): Point[] => {
    const [low, high]: [Point, Point] = [
      [s * (w + 0.25), h - 0.13, d + 0.2],
      [0, top, d + 0.2],
    ];
    const back = ([x, y, z]: Point): Point => [x, y, -z];
    const up = ([x, y, z]: Point): Point => [x, y + 0.1, z];
    const [A, B, C, D] = s > 0 ? [low, back(low), back(high), high] : [high, back(high), back(low), low];
    return [
      ...side(up(A), up(B), up(C), up(D)),
      ...side(D, C, B, A),
      ...side(A, D, up(D), up(A)).reverse(),
      ...side(B, A, up(A), up(B)),
      ...side(C, B, up(B), up(C)),
      ...side(D, C, up(C), up(D)),
    ];
  };
  const tree = (x: number, z: number, tall: number): Point[] => [
    ...cone([x, 0.5, z], tall * 0.6, 0.62, 0),
    ...cone([x, 0.5 + tall * 0.35, z], tall * 0.5, 0.45, 0),
  ];
  return [
    { colour: [0.27, 0.5, 0.2], corners: box([-3, -0.15, -2.1], [3, 0, 2.3]) },
    {
      colour: [0.72, 0.42, 0.22],
      corners: [
        ...box([-w, 0, -d], [w, h, d]),
        ...([
          [-w, h, d],
          [w, h, d],
          [0, top, d],
        ] as Point[]),
        ...([
          [w, h, -d],
          [-w, h, -d],
          [0, top, -d],
        ] as Point[]),
      ],
    },
    { colour: [0.3, 0.2, 0.55], corners: [...roof(1), ...roof(-1)] },
    { colour: [0.93, 0.85, 0.68], corners: box([-0.95, 0, d], [-0.15, 1.6, d + 0.05]) },
    { colour: [0.35, 0.68, 0.85], corners: box([0.3, 0.85, d], [1, 1.45, d + 0.05]) },
    { colour: [0.72, 0.68, 0.6], corners: box([-0.85, 0, d + 0.1], [-0.25, 0.03, 2.3]) },
    {
      colour: [0.33, 0.2, 0.1],
      corners: [...cone([-2.2, 0, 0.5], 0.6, 0.1, 0.1), ...cone([2.3, 0, -0.9], 0.6, 0.1, 0.1)],
    },
    { colour: [0.1, 0.38, 0.24], corners: [...tree(-2.2, 0.5, 2), ...tree(2.3, -0.9, 2.8)] },
  ];
}

/** An object in one file with its colours (glTF 2.0, binary). */
function glb(parts: Part[]): Buffer {
  const corners = Buffer.from(new Float32Array(parts.flatMap((p) => p.corners.flat())).buffer);
  let start = 0;
  const accessors = parts.map(({ corners: all }) => {
    const axis = (pick: typeof Math.min) => [0, 1, 2].map((k) => Math.fround(pick(...all.map((p) => p[k]!))));
    const made = { bufferView: 0, byteOffset: start, componentType: 5126, count: all.length, type: "VEC3" };
    start += all.length * 12;
    return { ...made, min: axis(Math.min), max: axis(Math.max) };
  });
  const json = JSON.stringify({
    asset: { version: "2.0" },
    scene: 0,
    scenes: [{ nodes: [0] }],
    nodes: [{ name: "Garden shed", mesh: 0 }],
    // Without directions of their own, faces are drawn flat, as the format says.
    meshes: [{ primitives: parts.map((_, i) => ({ attributes: { POSITION: i }, material: i })) }],
    materials: parts.map(({ colour }) => ({
      pbrMetallicRoughness: { baseColorFactor: [...colour, 1], metallicFactor: 0, roughnessFactor: 0.9 },
    })),
    accessors,
    bufferViews: [{ buffer: 0, byteLength: corners.length }],
    buffers: [{ byteLength: corners.length }],
  });
  const text = Buffer.from(json.padEnd(Math.ceil(json.length / 4) * 4));
  const head = (...n: number[]) => Buffer.from(new Uint32Array(n).buffer);
  const size = 12 + 8 + text.length + 8 + corners.length;
  return Buffer.concat([
    head(0x46546c67, 2, size),
    head(text.length, 0x4e4f534a),
    text,
    head(corners.length, 0x004e4942),
    corners,
  ]);
}

/** Hills under a sky: a photo that nobody took. */
const landscape = (sky: [string, string], hills: string[], sun: [number, number, string]) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="800" viewBox="0 0 1200 800">
  <defs><linearGradient id="s" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${sky[0]}"/><stop offset="1" stop-color="${sky[1]}"/></linearGradient></defs>
  <rect width="1200" height="800" fill="url(#s)"/><circle cx="${sun[0]}" cy="${sun[1]}" r="70" fill="${sun[2]}"/>
  ${hills
    .map((colour, i) => {
      const y = 430 + i * 95;
      return `<path d="M0 ${y} C 240 ${y - 150 + i * 40}, 430 ${y + 90}, 660 ${y - 10} S 1010 ${y - 130 + i * 50}, 1200 ${y + 20} V800 H0Z" fill="${colour}"/>`;
    })
    .join("")}</svg>`;

/** Beds of a garden, seen from above. */
const plan = `<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="800" viewBox="0 0 1200 800">
  <rect width="1200" height="800" fill="#f4efe2"/><rect x="60" y="60" width="1080" height="680" rx="26" fill="#cfe3b4"/>
  ${["#8d6bd1", "#d98bb0", "#e5b64a"].map((c, i) => `<rect x="${120 + i * 335}" y="120" width="290" height="230" rx="18" fill="#9c7650"/>${Array.from({ length: 12 }, (_, k) => `<circle cx="${165 + i * 335 + (k % 4) * 67}" cy="${170 + Math.floor(k / 4) * 65}" r="23" fill="${c}"/>`).join("")}`).join("")}
  <path d="M60 430 H1140" stroke="#e9dcc0" stroke-width="64"/><circle cx="300" cy="610" r="92" fill="#7fb6d6"/><circle cx="300" cy="610" r="92" fill="none" stroke="#b9b2a3" stroke-width="16"/>
  <g fill="#5e9a54"><circle cx="820" cy="600" r="84"/><circle cx="960" cy="640" r="62"/><circle cx="700" cy="660" r="48"/></g></svg>`;

const page = (title: string, rows: [string, string][], last: string) =>
  `<style>body{font:15px/1.6 sans-serif;margin:48px;color:#222}h1{font-size:30px}td{padding:10px 24px 10px 0;border-bottom:1px solid #ddd}</style>
  <h1>${title}</h1><table>${rows.map(([a, b]) => `<tr><td>${a}</td><td>${b}</td></tr>`).join("")}</table><p>${last}</p>`;

const COSTS = `Plant,Where,How many,Each (EUR),Total (EUR)
Lavender,Sunny bed,12,4.50,54.00
Rosemary,Sunny bed,4,5.20,20.80
Fern,Under the trees,6,7.90,47.40
Hosta,Under the trees,5,8.50,42.50
Clematis,Along the fence,3,14.00,42.00
`;

const QUOTES = `Roofer,Price (EUR),Gutters,Weeks to wait
Ridge & Sons,8400,yes,6
Slate House,7950,no,3
Hilltop Roofs,9100,yes,2
`;

/** Every file, in its folder; those of the last shelf, which has no name, are in none. */
export async function shelves(browser: Browser): Promise<Shelf[]> {
  const tab = await (await browser.newContext()).newPage();
  // Drawn by the page rather than photographed: a tab behind another one is not always painted.
  const photo = async (svg: string) => {
    const url = await tab.evaluate(async (from) => {
      const image = new Image();
      image.src = `data:image/svg+xml,${encodeURIComponent(from)}`;
      await image.decode();
      const canvas = document.createElement("canvas");
      [canvas.width, canvas.height] = [1200, 800];
      canvas.getContext("2d")!.drawImage(image, 0, 0);
      return canvas.toDataURL("image/jpeg", 0.86);
    }, svg);
    return Buffer.from(url.slice(url.indexOf(",") + 1), "base64");
  };
  const sheet = async (html: string) => {
    await tab.setContent(html);
    return tab.pdf({ format: "A4" });
  };
  const notes = (folder: string): Made[] =>
    FOLDERS.find((f) => f.name === folder)!.notes.map((note) => [
      `${note.title}.md`,
      Buffer.from(documentText(note)),
    ]);
  try {
    return [
      { name: "Trip to Lisbon", favorite: true, files: notes("Trip to Lisbon") },
      {
        name: "Garden renovation",
        files: [...notes("Garden renovation"), ["Plants and prices.csv", Buffer.from(COSTS)]],
      },
      { name: "House repairs", files: notes("House repairs") },
      { name: "Reading club", files: notes("Reading club") },
      {
        name: "",
        files: [
          [
            "Sunset over the river.jpg",
            await photo(
              landscape(["#5b4a9e", "#f6a96c"], ["#8a5a8f", "#5d3f74", "#34274f"], [840, 380, "#ffe3a3"]),
            ),
          ],
          [
            "Morning in the hills.jpg",
            await photo(
              landscape(["#7cc3ea", "#eaf6f4"], ["#9fcf9b", "#5fa777", "#2f6f5a"], [280, 190, "#fff6cf"]),
            ),
          ],
          ["Garden plan.jpg", await photo(plan)],
          [
            "Train tickets.pdf",
            await sheet(
              page(
                "Train to Lisbon",
                [
                  ["Leaves", "08:10"],
                  ["Arrives", "17:40"],
                  ["Seats", "41 and 42, by the window"],
                ],
                "Keep this page with you.",
              ),
            ),
          ],
          ["Quotes for the roof.csv", Buffer.from(QUOTES)],
          ["Garden shed.glb", glb(shed())],
        ],
      },
    ];
  } finally {
    await tab.context().close();
  }
}
