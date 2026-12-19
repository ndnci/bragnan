import { readFileSync } from "node:fs";
import { join } from "node:path";
import { locales } from "@bragnan/i18n";
import { describe, expect, it } from "vitest";
import { inLanguage, offlineReply, replyInLanguage, stepInLanguage, type DemoTexts } from "./requests";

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
    expect(model).toContain(offlineReply(en, "{excerpt}"));
  });

  it.each(locales.filter((code) => code !== "en"))("go to %s and back", (locale) => {
    const other = texts(locale);
    for (const [name, request] of Object.entries(en.requests)) {
      const shown = inLanguage(request, en, other);
      expect(shown).not.toBe(request);
      expect(inLanguage(shown, other, en)).toBe(request);
      const reply = replyInLanguage(offlineReply(en, request), en, other);
      expect(reply).toContain(other.requests[name]);
    }
    expect(Object.keys(other.plan)).toEqual(Object.keys(en.plan));
    for (const [name, step] of Object.entries(en.plan)) {
      const said = stepInLanguage({ ...step, status: "done" }, en, other);
      expect(said).toEqual({ ...other.plan[name], status: "done" });
    }
  });

  it("leave a text they do not know as it is", () => {
    expect(inLanguage("Book a flight", en, texts("fr"))).toBe("Book a flight");
    expect(replyInLanguage("Done.", en, texts("fr"))).toBeUndefined();
    expect(stepInLanguage({ title: "Fly" }, en, texts("fr"))).toEqual({ title: "Fly" });
  });
});
