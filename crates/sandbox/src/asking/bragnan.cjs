// Bragnan, for the program of an automation: use("find_rows", { table: "Books" }) gives what it found.
// What may be used was written with this version of the program and approved by its person. Anything else is refused.
const fs = require("node:fs");
const path = require("node:path");

class Refused extends Error {}

let asked = 0;
const wait = new Int32Array(new SharedArrayBuffer(4));

// It waits for the answer, so there is nothing to await. An await before it changes nothing.
function use(tool, args = {}) {
  asked += 1;
  const ask = path.join(__dirname, "out", `ask-${asked}.json`);
  fs.writeFileSync(`${ask}.part`, JSON.stringify({ tool, args }));
  fs.renameSync(`${ask}.part`, ask);
  const answer = path.join(__dirname, "in", `answer-${asked}`);
  while (!fs.existsSync(`${answer}.ready`)) Atomics.wait(wait, 0, 0, 20);
  const said = JSON.parse(fs.readFileSync(`${answer}.json`, "utf8"));
  if (said.error !== undefined) throw new Refused(said.error);
  return said.result;
}

module.exports = { use, Refused };
