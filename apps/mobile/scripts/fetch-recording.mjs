// Fetches what the demo answers from (ADR-0129): the recording that the Screenshots workflow makes of a
// real demo instance, the one of the demo on the web. Kept when it is there already; delete it to
// have the current one.
//
//   node scripts/fetch-recording.mjs              without it, the app is built less the demo
//   node scripts/fetch-recording.mjs --required   for the stores: their reviewers need the demo
import { rename, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";

const FROM = "https://raw.githubusercontent.com/ndnci/bragnan/screenshots/current/demo-data.json";
const { path, there } = createRequire(import.meta.url)("../recording.js");

async function recording() {
  const res = await fetch(FROM, { signal: AbortSignal.timeout(30_000) });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const text = await res.text();
  const { version, accounts } = JSON.parse(text);
  if (version !== 1 || !accounts?.lived) throw new Error("not a recording this app can read");
  return text;
}

if (!there) {
  try {
    const text = await recording();
    // At once: a download cut short is never taken for a recording.
    await writeFile(`${path}.part`, text);
    await rename(`${path}.part`, path);
    console.log(`The demo's recording is in ${path}`);
  } catch (e) {
    const why = `The demo's recording could not be fetched (${e instanceof Error ? e.message : e})`;
    if (process.argv.includes("--required")) {
      console.error(`${why}.`);
      process.exitCode = 1;
    } else console.warn(`${why}: this app has no demo.`);
  }
}
