// Puts the page on which the phone app draws a terminal of the server (ADR-0263) where the web app serves it, with
// the files of xterm.js as they were published: node scripts/phone-terminal.mjs
import { copyFileSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const here = dirname(fileURLToPath(import.meta.url));
const out = resolve(here, "../public/terminal");
const find = createRequire(import.meta.url).resolve;

mkdirSync(out, { recursive: true });
for (const file of readdirSync(join(here, "terminal")))
  copyFileSync(join(here, "terminal", file), join(out, file));
copyFileSync(find("@xterm/xterm/css/xterm.css"), join(out, "xterm.css"));
copyFileSync(find("@xterm/xterm/lib/xterm.js"), join(out, "xterm.js"));
copyFileSync(find("@xterm/addon-fit/lib/addon-fit.js"), join(out, "addon-fit.js"));
// The keyboard of Android, as on the web.
const keyboard = readFileSync(resolve(here, "../src/lib/softKeyboard.ts"), "utf8");
const { ESNext } = ts.ModuleKind;
const script = ts.transpileModule(keyboard, {
  compilerOptions: { module: ESNext, target: ts.ScriptTarget.ES2020 },
});
writeFileSync(join(out, "keyboard.js"), script.outputText);
console.log(`The page of a terminal for the phone app: ${out}`);
