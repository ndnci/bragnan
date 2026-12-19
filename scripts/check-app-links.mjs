#!/usr/bin/env node
// No dead links to the app or to its documentation (ADR-0081). Checks, over the files Git tracks:
//  - addresses of the app's screens in the documentation, the code and the translations, against
//    contracts/app-routes.json (written from apps/web/src/lib/routes.ts);
//  - pages of the documentation named by the app, the server and the installer, against docs/.
// Links between pages of the documentation are checked by its own build (VitePress).
// Usage: node scripts/check-app-links.mjs
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const { paths } = JSON.parse(readFileSync(join(root, "contracts/app-routes.json"), "utf8"));
const patterns = paths.map((p) => p.split("/").filter(Boolean));
const screens = new Set(patterns.map((p) => p[0]).filter(Boolean));

/** Whether the app has this address; `{id}`, `<id>` or `…` stand for anything in it. */
export function known(address) {
  const parts = address
    .replace(/[?#].*$/, "")
    .split("/")
    .filter(Boolean);
  const open = (part) => /^(\{[^}]*\}|<[^>]*>|…|\.\.\.)$/.test(part);
  return patterns.some((want) => {
    for (const [i, w] of want.entries()) {
      if (w === "{trail...}") return parts.length > i;
      if (parts[i] === undefined) return false;
      if (w !== parts[i] && !(w.startsWith("{") && (open(parts[i]) || /[0-9.]/.test(parts[i])))) return false;
    }
    return parts.length === want.length;
  });
}

/** A page of the documentation and, when named, its heading. */
export function page(address) {
  const [path, anchor] = address.replace(/^docs\//, "").split("#");
  const base = path.replace(/\.md$/, "").replace(/\/$/, "");
  const file = [`docs/${base}.md`, `docs/${base}/index.md`].find((f) => existsSync(join(root, f)));
  if (!file) return false;
  if (!anchor) return true;
  const headings = readFileSync(join(root, file), "utf8").matchAll(/^#{1,6}\s+(.+?)\s*(?:\{#([\w-]+)\})?$/gm);
  return [...headings].some(([, title, id]) => (id ?? slug(title)) === anchor);
}

/** The anchor VitePress gives a heading. */
function slug(title) {
  return title
    .replace(/`|\*\*|\[([^\]]*)\]\([^)]*\)/g, "$1")
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/[\s~`!@#$%^&*()\-_+=[\]{}|\\;:"'“”‘’<>,.?/]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

const files = execFileSync("git", ["ls-files", "-co", "--exclude-standard"], { cwd: root, encoding: "utf8" })
  .split("\n")
  .filter((f) => f && existsSync(join(root, f)));
// Decisions (docs/architecture/adr) tell what was true on their date: they are left as they are.
const PROSE = /^(docs\/(?!architecture\/adr\/).*\.md|README[^/]*\.md)$/;
const CODE =
  /^(crates\/.*\.rs|apps\/(web|mobile|extension)\/(src|entrypoints|public)\/.*\.(tsx?|js)|deploy\/.*\.(sh|yml))$/;
const TEXTS = /^packages\/i18n\/messages\/.*\.json$/;
// Where an address of the app can be read in each kind of file.
const ADDRESSES = [
  [PROSE, /`(\/[a-z][^`\s]*)`/g],
  [PROSE, /https:\/\/[a-z0-9.-]*example\.[a-z]+(\/[a-z][^\s)`"'*]*)/g],
  [CODE, /\{(?:public_url|base)\}(\/[a-z][^"`\s]*)/g],
  [CODE, /(?:href=|router\.(?:push|replace)\()"(\/[a-z][^"]*)"/g],
  [TEXTS, /[\s("“«](\/[a-z][\w-]*(?:\/[\w-]+)+)/g],
];
const PAGES = [
  [CODE, /(?:https:\/\/docs\.bragnan\.com\/|(?<![\w/.-])(?=docs\/))([\w/.#-]+[\w/])/g],
  [TEXTS, /(?:https:\/\/docs\.bragnan\.com\/|(?<![\w/.-])(?=docs\/))([\w/.#-]+[\w/])/g],
  [/^README[^/]*\.md$/, /https:\/\/docs\.bragnan\.com\/([\w/.#-]+[\w/])/g],
];

const dead = [];
for (const file of files) {
  if (![PROSE, CODE, TEXTS].some((kind) => kind.test(file)) || /\.test\.|\/tests\//.test(file)) continue;
  const text = readFileSync(join(root, file), "utf8");
  const at = (index) => `${file}:${text.slice(0, index).split("\n").length}`;
  for (const [kind, pattern] of ADDRESSES) {
    if (!kind.test(file)) continue;
    for (const m of text.matchAll(pattern)) {
      const address = m[1].replace(/[.,;:)]+$/, "");
      if (screens.has(address.split(/[/?#]/)[1]) && !known(address)) dead.push(`${at(m.index)}  ${address}`);
    }
  }
  for (const [kind, pattern] of PAGES) {
    if (!kind.test(file)) continue;
    for (const m of text.matchAll(pattern)) {
      // The demo and assets published beside the pages, and sources outside of them.
      if (/^(docs\/)?(demo|assets|public)\b/.test(m[1]) || /\.(png|svg|json|yml)$/.test(m[1])) continue;
      if (!page(m[1])) dead.push(`${at(m.index)}  ${m[1]} (documentation)`);
    }
  }
}
if (dead.length > 0) {
  console.error(`Dead links (${dead.length}):\n${dead.map((d) => `  ${d}`).join("\n")}`);
  process.exit(1);
}
console.log(
  `Links to the app and to its documentation: all ${paths.length} addresses checked against, none dead.`,
);
