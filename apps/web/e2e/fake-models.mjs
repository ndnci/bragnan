// Test-only stand-in for a model host for the end-to-end run (scripts/e2e.sh starts it on
// 127.0.0.1:$PORT). It serves the five files of one tiny model, the model file slowly so the page
// can show the download, and writes the catalog that points at it ($CATALOG), which the API and
// the worker read through BRAGNAN_TEST_EMBEDDING_CATALOG (test mode only). The files are not a
// real model: in test mode an installed model without the engine is the hashed test embedder.
// Never use it outside tests.
import { createHash } from "node:crypto";
import { writeFileSync } from "node:fs";
import { createServer } from "node:http";

const port = Number(process.env.PORT ?? 18095);
const catalog = process.env.CATALOG;
const names = [
  "model.onnx",
  "tokenizer.json",
  "config.json",
  "special_tokens_map.json",
  "tokenizer_config.json",
];
const files = new Map(
  names.map((name) => [
    name,
    Buffer.from(`the ${name} of the end-to-end test model\n`.repeat(name === "model.onnx" ? 4000 : 20)),
  ]),
);
const sha256 = (b) => createHash("sha256").update(b).digest("hex");
const base = `http://127.0.0.1:${port}`;

if (catalog) {
  const model = {
    id: "e2e-mini",
    name: "Test mini model",
    tier: "recommended",
    version: "0123456789ab",
    languages: ["multi"],
    dimensions: 64,
    license: "MIT",
    source: `${base}/e2e-mini`,
    memory_mb: 64,
    cores: 1,
    files: names.map((name) => ({
      name,
      url: `${base}/files/${name}`,
      sha256: sha256(files.get(name)),
      size: files.get(name).length,
    })),
  };
  writeFileSync(catalog, JSON.stringify({ models: [model] }, null, 2));
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

createServer(async (req, res) => {
  const name = decodeURIComponent((req.url ?? "").replace(/^\/files\//, ""));
  const body = files.get(name);
  if (!req.url?.startsWith("/files/") || !body) {
    res.writeHead(404).end();
    return;
  }
  res.writeHead(200, { "content-type": "application/octet-stream", "content-length": body.length });
  if (name !== "model.onnx") {
    res.end(body);
    return;
  }
  // About six seconds for the model file.
  const parts = 15;
  const step = Math.ceil(body.length / parts);
  for (let i = 0; i < body.length; i += step) {
    res.write(body.subarray(i, i + step));
    await sleep(400);
  }
  res.end();
}).listen(port, "127.0.0.1");
