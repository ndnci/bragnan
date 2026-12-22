import { expect, it } from "vitest";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { locales } from "./index";

const messages = join(__dirname, "..", "messages");
const file = join(messages, "shared", "mobile.json");

interface Web {
  tools: { names: Record<string, string> };
  run: { approval: { outsideContent: string; unknownAddress: string } };
}

/**
 * The texts of the web app that the phone app says too: the names of the tools, and why an action asks.
 * Their catalogs are too big for a phone, and a second translation could say something else.
 */
function shared() {
  return Object.fromEntries(
    locales.map((locale) => {
      const web = JSON.parse(readFileSync(join(messages, `${locale}.json`), "utf8")) as Web;
      const { outsideContent, unknownAddress } = web.run.approval;
      return [locale, { tools: web.tools.names, approval: { outsideContent, unknownAddress } }];
    }),
  );
}

// After a change to one of these texts: pnpm --filter @bragnan/i18n shared:write
it("the phone app has the same texts as the web app", () => {
  const now = shared();
  if (process.env.WRITE_SHARED) {
    mkdirSync(join(messages, "shared"), { recursive: true });
    writeFileSync(file, `${JSON.stringify(now, null, 2)}\n`);
  }
  expect(JSON.parse(readFileSync(file, "utf8"))).toEqual(now);
});
