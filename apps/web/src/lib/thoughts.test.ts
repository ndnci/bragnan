import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { writtenIn } from "@bragnan/client/work";
import { describe, expect, it } from "vitest";

describe("a thought in another language", () => {
  const folder = join(import.meta.dirname, "../../../../packages/i18n/messages");
  const locales = readdirSync(folder).flatMap((f) => /^([a-z]{2})\.json$/.exec(f)?.[1] ?? []);
  /** Sentences of the interface, in the language of the catalog: about as long as a thought. */
  const sentences = (locale: string) => {
    const { tips } = JSON.parse(readFileSync(join(folder, `${locale}.json`), "utf8")) as { tips: object };
    const all = (value: unknown): string[] =>
      typeof value === "string" ? [value] : Object.values(value as object).flatMap(all);
    return all(tips).filter(
      (text) => text.length > (/^(zh|ja|ko)$/.test(locale) ? 24 : 60) && !text.includes("{"),
    );
  };
  const english = "The user wants a trip in April, so I need to compare the flights and then the hotels.";
  const chinese = "用户想在四月旅行，我需要先比较航班，然后再看酒店和天气。";

  it("is told from one of the person's", () => {
    expect(locales).toHaveLength(22);
    for (const locale of locales) {
      const texts = sentences(locale);
      expect(texts.length, locale).toBeGreaterThan(5);
      const wrong = texts.filter((text) => writtenIn(text, locale) === "other");
      expect(wrong.length / texts.length, `${locale}: ${wrong[0]}`).toBeLessThan(0.02);
      expect(writtenIn(english, locale), locale).toBe(locale === "en" ? "theirs" : "other");
      expect(writtenIn(chinese, locale), locale).toBe(locale === "zh" ? "theirs" : "other");
    }
  });

  it("is found in most sentences in English", () => {
    const texts = sentences("en");
    const found = texts.filter((text) => writtenIn(text, "fr") === "other");
    expect(found.length / texts.length).toBeGreaterThan(0.8);
  });

  it("says nothing of a few words", () => {
    expect(writtenIn("Next", "fr")).toBe("unsure");
    expect(writtenIn("Palma, 48 €", "fr")).toBe("unsure");
  });
});
