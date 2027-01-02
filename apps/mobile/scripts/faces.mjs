// Writes src/ui/faces.ts from the drawn avatars of the web.
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const from = new URL("../../web/public/avatars/", import.meta.url);
const ids = ["f1", "f2", "f3", "f4", "f5", "m1", "m2", "m3", "m4", "m5"];

export const faces = () =>
  `// The drawn avatars of apps/web/public/avatars, which the phone app has without asking the server.
// Written by \`node apps/mobile/scripts/faces.mjs\`; tests/faces.test.mjs compares both.

// prettier-ignore
export const FACES: Record<string, string> = {
${ids.map((id) => `  ${id}: ${JSON.stringify(readFileSync(new URL(`${id}.svg`, from), "utf8").trim())},`).join("\n")}
};
`;

if (process.argv[1] === fileURLToPath(import.meta.url))
  writeFileSync(new URL("../src/ui/faces.ts", import.meta.url), faces());
