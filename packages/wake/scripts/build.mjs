// Makes the files that listen for the phrase, for the web app to serve: the engine (the WebAssembly of
// the official `sherpa-onnx` package, unchanged), its model, and the worker around it.
//
// node scripts/build.mjs [folder]   (apps/web/public/wake by default)
//
// The package is made for Node: the JavaScript in front of its WebAssembly refuses to start elsewhere,
// because it reads files from the disk. Four lines of it are changed here, so that it keeps its files in
// memory. A new version of the package that moves them stops the build.
import { build, transform } from "esbuild";
import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const engine = JSON.parse(readFileSync(join(here, "engine.json"), "utf8"));
const root = resolve(process.argv[2] ?? join(here, "../../apps/web/public/wake"));
const out = join(root, engine.version);
const from = dirname(createRequire(import.meta.url).resolve(engine.package));

const sha256 = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");
function checked(path, expected) {
  if (sha256(path) !== expected) throw new Error(`${path} is not the file engine.json expects`);
  return path;
}
const source = (name) => readFileSync(checked(join(from, name), engine.files[name]), "utf8");
function once(text, before, after) {
  if (text.split(before).length !== 2) throw new Error(`the engine no longer has, once: ${before}`);
  return text.replace(before, () => after);
}

/** What the engine asks of Node's `path`, for files kept in memory. */
function paths() {
  const parts = (p) =>
    p.split("/").reduce((o, s) => {
      if (s === "..") o.pop();
      else if (s && s !== ".") o.push(s);
      return o;
    }, []);
  const isAbsolute = (p) => p.startsWith("/");
  const normalize = (p) => (isAbsolute(p) ? "/" : "") + parts(p).join("/") || ".";
  const join = (...a) => normalize(a.filter(Boolean).join("/"));
  const resolve = (...a) => normalize("/" + a.reduce((o, p) => (isAbsolute(p) ? p : `${o}/${p}`), ""));
  const relative = (_, to) => parts(resolve(to)).join("/");
  const dirname = (p) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/")) || "/" : ".");
  const basename = (p) => p.split("/").filter(Boolean).pop() ?? "";
  return { isAbsolute, normalize, join, dirname, basename, posix: { resolve, relative } };
}

let glue = source("sherpa-onnx-wasm-nodejs.js");
glue = once(glue, 'var nodePath=require("path");', `var nodePath=(${paths})();`);
glue = once(
  glue,
  'if(!ENVIRONMENT_IS_NODE){throw new Error("NODERAWFS is currently only supported on Node.js environment.")}',
  'Module["FS"]=FS;',
);
glue = once(glue, "for(var _key in NODERAWFS){", "if(ENVIRONMENT_IS_NODE)for(var _key in NODERAWFS){");
glue = once(
  glue,
  'var ENVIRONMENT_IS_NODE=globalThis.process?.versions?.node&&globalThis.process?.type!="renderer";',
  "var ENVIRONMENT_IS_NODE=false;",
);

/** The two files that speak to it hand themselves over the way Node's modules do. */
const wrapped = (name, file) =>
  `const ${name}=(()=>{const process={versions:{node:""}},module={exports:{}};${source(file)}\nreturn module.exports})();`;

/** Older than what runs the engine: a phone too old for it can still say so. */
const target = "chrome80";
const names = Object.keys(engine.model.files);
const done = join(out, "worker.js");
const bundle = await build({
  entryPoints: [join(here, "src/worker.ts")],
  bundle: true,
  write: false,
  minify: true,
  format: "iife",
  target,
});
// esbuild leaves what is put in front of a bundle as it is: the engine's own files are rewritten apart.
const before = [glue, wrapped("kws", "sherpa-onnx-kws.js"), wrapped("asr", "sherpa-onnx-asr.js")].join("\n");
const front = await transform(before, { target, minifyWhitespace: true, minifySyntax: true });

const page = await build({
  entryPoints: [join(here, "src/phone.ts")],
  bundle: true,
  write: false,
  minify: true,
  format: "iife",
  target,
});
/** Its address does not change with the version: an app installed long ago finds it. */
const html = `<!doctype html>
<html lang="en">
<meta charset="utf-8" />
<title>Bragnan</title>
<script src="${engine.version}/phone.js"></script>
</html>
`;

mkdirSync(out, { recursive: true });
for (const old of readdirSync(root)) if (old !== engine.version) rmSync(join(root, old), { recursive: true });
writeFileSync(join(root, "phone.html"), html);
writeFileSync(join(out, "phone.js"), page.outputFiles[0].text);
writeFileSync(done, `${front.code}\n${bundle.outputFiles[0].text}`);
copyFileSync(join(here, "src/tap.js"), join(out, "tap.js"));
const wasm = "sherpa-onnx-wasm-nodejs.wasm";
const copies = [
  [join(from, wasm), join(out, "engine.wasm"), engine.files[wasm]],
  ...names.map((n) => [join(here, "model", n), join(out, n), engine.model.files[n]]),
];
for (const [a, b, sum] of copies) if (!existsSync(b) || sha256(b) !== sum) copyFileSync(checked(a, sum), b);
console.log(`The files that listen for the phrase: ${out}`);
