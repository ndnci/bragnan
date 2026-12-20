import { readFileSync } from "node:fs";
import { join } from "node:path";
import { locales } from "@bragnan/i18n";
import { describe, expect, it } from "vitest";
import { documentText, inLanguage, offlineReply, translator, type DemoTexts, type Fiction } from "./requests";

const root = join(__dirname, "../../../../..");
const texts = (locale: string) =>
  (
    JSON.parse(readFileSync(join(root, `packages/i18n/messages/${locale}.json`), "utf8")) as {
      demo: DemoTexts;
    }
  ).demo;
const fiction = (locale: string) =>
  JSON.parse(readFileSync(join(root, `packages/i18n/messages/demo/${locale}.json`), "utf8")) as Fiction;
const spoken = (locale: string) => ({ demo: texts(locale), fiction: fiction(locale) });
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
    const say = translator(spoken("en"), spoken(locale));
    for (const [name, request] of Object.entries(en.requests)) {
      const shown = inLanguage(request, en, other);
      expect(shown).not.toBe(request);
      expect(inLanguage(shown, other, en)).toBe(request);
      expect(say(offlineReply(en, request))).toBe(offlineReply(other, other.requests[name]!));
    }
    expect(Object.keys(other.plan)).toEqual(Object.keys(en.plan));
    for (const [name, step] of Object.entries(en.plan)) {
      expect(say(step.title)).toBe(other.plan[name]!.title);
      expect(say(step.about)).toBe(other.plan[name]!.about);
    }
  });

  it.each(locales.filter((code) => code !== "en"))("so does what the account holds: %s", (locale) => {
    const say = translator(spoken("en"), spoken(locale));
    const [from, to] = [fiction("en"), fiction(locale)];
    for (const [id, document] of Object.entries(from.documents)) {
      expect(say(document.title)).toBe(to.documents[id]!.title);
      expect(say(documentText(document))).toBe(documentText(to.documents[id]!));
    }
    for (const [id, title] of Object.entries(from.tasks!)) {
      expect(say(title as string)).toBe(to.tasks![id]);
      expect(say(`Updated the task “${title as string}”.`)).toBe(
        `Updated the task “${to.tasks![id] as string}”.`,
      );
    }
  });

  it("leave a text they do not know as it is", () => {
    expect(inLanguage("Book a flight", en, texts("fr"))).toBe("Book a flight");
    const say = translator(spoken("en"), spoken("fr"));
    expect(say("Done.")).toBe("Done.");
    expect(say("Sam Rivera")).toBe("Sam Rivera");
    expect(say("Updated the task “Feed the cat”.")).toBe("Updated the task “Feed the cat”.");
  });
});
