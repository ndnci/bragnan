// Runs the tests written with a program, beside it, and says how they ended.
const fs = require("node:fs");
const path = require("node:path");
const { run } = require("node:test");
const { spec } = require("node:test/reporters");

const told = { ran: 0, failed: [] };
const stream = run({ files: [path.resolve("in/program_test.js")], isolation: "none" });
// A suite is counted by what is in it.
const one = (done) => (e) => {
  if (e.details?.type === "suite") return;
  told.ran += 1;
  if (!done && told.failed.length < 20) told.failed.push(e.name);
};
stream.on("test:pass", one(true));
stream.on("test:fail", one(false));
stream.on("end", () => {
  fs.mkdirSync("out", { recursive: true });
  fs.writeFileSync("out/tests.json", JSON.stringify(told));
});
stream.compose(spec).pipe(process.stderr);
