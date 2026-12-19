// Serves the static demo (`BRAGNAN_DEMO_BUILD=1 next build` writes it to out/) under /demo, as the
// documentation site does: the demo's own tests run against exactly what is published.
import { createReadStream } from "node:fs";
import { stat } from "node:fs/promises";
import { createServer } from "node:http";
import { extname, join, normalize } from "node:path";

const root = join(import.meta.dirname, "..", "out");
const base = "/demo";
const port = Number(process.env.DEMO_PORT ?? 13210);
const types = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".css": "text/css",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".woff2": "font/woff2",
  ".txt": "text/plain; charset=utf-8",
  ".ico": "image/x-icon",
  ".webmanifest": "application/manifest+json",
};

async function file(path) {
  const s = await stat(path).catch(() => null);
  if (s?.isFile()) return path;
  if (s?.isDirectory()) return file(join(path, "index.html"));
  if (!extname(path)) return file(`${path}.html`);
  return null;
}

createServer(async (req, res) => {
  const url = new URL(req.url ?? "/", "http://localhost");
  if (!url.pathname.startsWith(base)) {
    res.writeHead(404).end();
    return;
  }
  // `normalize` keeps every path inside the folder: ".." cannot climb out of it.
  const path = await file(
    join(root, normalize(decodeURIComponent(url.pathname.slice(base.length))).replace(/^(\.\.[/\\])+/, "")),
  );
  if (!path) {
    // An address that depends on what the account holds: the documentation site's 404 page hands
    // it to the demo (docs/.vitepress/theme/components/DemoAddress.vue).
    const at = url.pathname.slice(base.length) + url.search;
    if (extname(url.pathname) === "" || /\/apps\//.test(url.pathname))
      res.writeHead(302, { location: `${base}/?at=${encodeURIComponent(at)}` }).end();
    else res.writeHead(404).end();
    return;
  }
  res.writeHead(200, { "content-type": types[extname(path)] ?? "application/octet-stream" });
  createReadStream(path).pipe(res);
}).listen(port, "127.0.0.1");
