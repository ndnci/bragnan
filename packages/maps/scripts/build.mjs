// Makes the page of the streets (ADR-0280) for the web app to serve: MapLibre, its worker, and what draws the points.
//
// node scripts/build.mjs [folder]   (apps/web/public/maps by default)
import { build } from "esbuild";
import { copyFileSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const library = dirname(createRequire(import.meta.url).resolve("maplibre-gl/package.json"));
const { version } = JSON.parse(readFileSync(join(library, "package.json"), "utf8"));
const root = resolve(process.argv[2] ?? join(here, "../../apps/web/public/maps"));
const out = join(root, version);

mkdirSync(out, { recursive: true });
for (const old of readdirSync(root)) if (old !== version) rmSync(join(root, old), { recursive: true });
await build({
  entryPoints: { streets: join(here, "src/page.ts") },
  outdir: out,
  bundle: true,
  minify: true,
  format: "iife",
  // What MapLibre itself runs on.
  target: ["chrome105", "safari16", "firefox114"],
});
// Named .js: not every server knows .mjs as a script, and a browser refuses a worker that is not one.
copyFileSync(join(library, "dist/maplibre-gl-worker.mjs"), join(out, "worker.js"));
copyFileSync(join(library, "LICENSE.txt"), join(out, "LICENSE.txt"));
writeFileSync(
  join(root, "streets.html"),
  `<!doctype html>
<html lang="en">
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>Bragnan</title>
<link rel="stylesheet" href="${version}/streets.css" />
<div id="map"></div>
<script src="${version}/streets.js"></script>
</html>
`,
);
console.log(`The page of the streets: ${out}`);
