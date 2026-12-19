import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { inLanguage, replyInLanguage, type DemoTexts } from "./requests";

const root = join(__dirname, "../../../../..");
const texts = (locale: string) =>
  (
    JSON.parse(readFileSync(join(root, `packages/i18n/messages/${locale}.json`), "utf8")) as {
      demo: DemoTexts;
    }
  ).demo;
const en = texts("en");

describe("the demo's requests in the page's language", () => {
  it("are the ones the recorder sends", () => {
    const recorder = readFileSync(join(root, "apps/web/screenshots/readme.spec.ts"), "utf8");
    const sent = /const REQUESTS = \[([^\]]*)\]/.exec(recorder)![1]!;
    expect([...sent.matchAll(/"([^"]+)"/g)].map((m) => m[1])).toEqual(Object.values(en.requests));
  });

  it("the reply is the offline model's", () => {
    const model = readFileSync(join(root, "crates/providers/src/fake.rs"), "utf8").replace(/\\\n\s*/g, "");
    expect(model).toContain(en.offlineReply.replace("{request}", "{excerpt}"));
  });

  it.each(["fr", "it", "es", "de"])("go to %s and back", (locale) => {
    const other = texts(locale);
    for (const [name, request] of Object.entries(en.requests)) {
      const shown = inLanguage(request, en, other);
      expect(shown).not.toBe(request);
      expect(inLanguage(shown, other, en)).toBe(request);
      const reply = replyInLanguage(en.offlineReply.replace("{request}", request), en, other);
      expect(reply).toContain(other.requests[name]);
    }
  });

  it("leave a text they do not know as it is", () => {
    expect(inLanguage("Book a flight", en, texts("fr"))).toBe("Book a flight");
    expect(replyInLanguage("Done.", en, texts("fr"))).toBeUndefined();
  });
});
