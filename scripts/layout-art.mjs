#!/usr/bin/env node
// The arrangements of the home screen drawn in characters (ADR-0156), from the zones of contracts/layouts.json,
// with their English names: contracts/layouts.txt, which `bragnan settings layouts` prints, and the same drawings of a wide screen inside
// the installer, which is one file.
//
//   node scripts/layout-art.mjs          writes both
//   node scripts/layout-art.mjs --check  says whether they are up to date (CI)
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const at = (path) => fileURLToPath(new URL(`../${path}`, import.meta.url));
const DRAWINGS = "contracts/layouts.txt";
const INSTALLER = "deploy/install/install.sh";
const START = "# <layouts> written by scripts/layout-art.mjs";
const END = "# </layouts>";

/** A character is one unit wide and two high. Each kind has characters of its own, which are coloured by them. */
function draw(zones, width, height) {
  const rows = height / 2;
  const grid = Array.from({ length: rows }, () => Array(width).fill(" "));
  const put = (x, y, c) => {
    if (grid[y]?.[x] !== undefined) grid[y][x] = c;
  };
  const fill = (x0, x1, y0, y1, c) => {
    for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) put(x, y, c);
  };
  const box = (x0, x1, y0, y1, [tl, tr, bl, br, h, v]) => {
    fill(x0, x1, y0, y0, h);
    fill(x0, x1, y1, y1, h);
    fill(x0, x0, y0, y1, v);
    fill(x1, x1, y0, y1, v);
    put(x0, y0, tl);
    put(x1, y0, tr);
    put(x0, y1, bl);
    put(x1, y1, br);
  };
  // What is behind first.
  const order = ["panel", "line"];
  for (const { kind, at: place } of [...zones].sort(
    (a, b) => order.indexOf(b.kind) - order.indexOf(a.kind),
  )) {
    const [x, y, w, h] = place;
    const x0 = Math.round(x);
    const x1 = Math.max(x0, Math.round(x + w) - 1);
    const y0 = Math.floor(y / 2);
    const y1 = Math.max(y0, Math.ceil((y + h) / 2) - 1);
    if (kind === "sphere") {
      const inside = (i, half) =>
        Math.hypot(i + 0.5 - x - w / 2, half + 0.5 - y - h / 2) <= Math.min(w, h) / 2;
      for (let j = y0; j <= y1; j++)
        for (let i = x0; i <= x1; i++) {
          const [top, bottom] = [inside(i, 2 * j), inside(i, 2 * j + 1)];
          if (top || bottom) put(i, j, top && bottom ? "█" : top ? "▀" : "▄");
        }
    } else if (kind === "question") fill(x0, x1, y0, y0, "▓");
    else if (kind === "list") for (let j = y0; j <= y1; j += 2) fill(x0, x1, j, j, "▒");
    else if (kind === "preview") fill(x0, x1, y0, y1, "░");
    else if (kind === "answer") {
      fill(x0, x1, y0, y1 - 1, "─");
      fill(x0, x0 + Math.ceil((x1 - x0) * 0.6), y1, y1, "─");
    } else if (kind === "steps" || kind === "pill") {
      for (let i = x0; i <= x1; i += 2) put(i, y0, "•");
    } else if (kind === "line") {
      if (w < h) fill(x0, x0, y0, y1, "┊");
      else fill(x0, x1, y0, y0, "┈");
    } else if (kind === "panel") fill(x1, x1, 0, rows - 1, "┊");
    else if (kind === "box") box(x0, x1, y0, Math.max(y1, y0 + 2), "╔╗╚╝═║");
    else throw new Error(`no drawing for ${kind}`);
  }
  const line = "─".repeat(width);
  return [`╭${line}╮`, ...grid.map((r) => `│${r.join("")}│`), `╰${line}╯`].join("\n");
}

const contract = JSON.parse(readFileSync(at("contracts/layouts.json"), "utf8"));
const texts = JSON.parse(readFileSync(at("packages/i18n/messages/en.json"), "utf8")).settings.layout;
const said = (list, words, width) =>
  list.map(({ id, zones }) => ({
    id,
    name: words.names[id],
    about: words.hints[id],
    drawing: draw(zones, width, 40),
  }));
const wide = said(contract.layouts, texts, 64);
const phones = said(contract.phones, texts.phone, 24);

const drawings = Object.entries({ wide, phone: phones })
  .flatMap(([screen, list]) => list.map((l) => `# ${screen} ${l.id}\n${l.name}\n${l.about}\n${l.drawing}\n`))
  .join("");

const inInstaller = [
  START,
  `LAYOUTS="${wide.map((l) => l.id).join(" ")}"`,
  "about_layout() { # its name and what it is",
  '  case "$1" in',
  ...wide.map((l) => `    ${l.id}) printf '%s' '${`${l.name}: ${l.about}`.replaceAll("'", "’")}' ;;`),
  "  esac",
  "}",
  "draw_layout() {",
  '  case "$1" in',
  ...wide.map((l) => `    ${l.id}) cat <<'DRAWING'\n${l.drawing}\nDRAWING\n      ;;`),
  "  esac",
  "}",
  END,
].join("\n");

const installer = readFileSync(at(INSTALLER), "utf8");
const [from, to] = [installer.indexOf(START), installer.indexOf(END)];
if (from < 0 || to < from) throw new Error(`${INSTALLER} has no place for the drawings`);
const wanted = {
  [DRAWINGS]: drawings,
  [INSTALLER]: installer.slice(0, from) + inInstaller + installer.slice(to + END.length),
};

let late = false;
for (const [path, text] of Object.entries(wanted)) {
  let now = "";
  try {
    now = readFileSync(at(path), "utf8");
  } catch {
    // Not written yet.
  }
  if (now === text) continue;
  late = true;
  if (process.argv.includes("--check")) console.error(`${path} is not up to date`);
  else {
    writeFileSync(at(path), text);
    console.log(`${path} written`);
  }
}
if (late && process.argv.includes("--check")) {
  console.error("Run: node scripts/layout-art.mjs");
  process.exit(1);
}
if (!late) console.log("The drawings of the arrangements are up to date.");
