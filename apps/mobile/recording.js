// The recording the demo answers from (ADR-0129): an input of the build, never a file of the repository.
// scripts/fetch-recording.mjs fetches it; without it the app is the same, less the demo.
const { existsSync } = require("node:fs");
const { join } = require("node:path");

const path = join(__dirname, "assets", "demo-data.json");

module.exports = { path, there: existsSync(path) };
