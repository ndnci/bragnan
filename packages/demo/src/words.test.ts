import { readFileSync } from "node:fs";
import { join } from "node:path";
import { parseMarkdown } from "@bragnan/client";
import { valueOf } from "@bragnan/client/formula";
import { chartPoints, readView, startingScope, type CardsView } from "@bragnan/client/views";
import { locales } from "@bragnan/i18n";
import { describe, expect, it } from "vitest";
import {
  documentText,
  inLanguage,
  offlineReply,
  replyTo,
  titleFrom,
  translator,
  type DemoTexts,
  type Fiction,
} from "./words";

const root = join(__dirname, "../../..");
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

  it.each(locales)("the answer with the views is drawn whole in %s", (locale) => {
    const blocks = parseMarkdown(replyTo(texts(locale), "budget"));
    const views = blocks.flatMap((b) => (b.kind === "code" ? [readView(b)] : []));
    expect(views.map((v) => v?.state)).toEqual(Array(6).fill("ready"));
    const scope = startingScope(blocks);
    // Two people, four nights at 72 euros.
    const stats = views.flatMap((v) =>
      v?.state === "ready" && v.view.name === "stats" ? v.view.data.items : [],
    );
    expect(stats.map((s) => valueOf(s.value, scope))).toEqual([752, 376]);
    const bars = views.flatMap((v) =>
      v?.state === "ready" && v.view.name === "chart" ? [v.view.data] : [],
    )[1]!;
    expect(chartPoints(bars, bars.series[0]!, scope)[1]).toEqual([1, 376]);
  });

  it.each(locales)("the quantities fill the document in %s", (locale) => {
    const blocks = parseMarkdown(replyTo(texts(locale), "plants"));
    const views = blocks.flatMap((b) => (b.kind === "code" ? [readView(b)] : []));
    expect(views.map((v) => (v?.state === "ready" ? v.view.name : v))).toEqual(["cards", "document"]);
    const [cards, document] = views.flatMap((v) => (v?.state === "ready" ? [v.view.data] : []));
    const { items, total } = cards as CardsView;
    const scope = Object.fromEntries(items.map((i) => [i.quantity!.name, i.quantity!.value]));
    expect(valueOf(total!.value, scope)).toBeCloseTo(126.1);
    // The document names each plant and counts what is left of the 3,000 euros.
    const { text } = document as { text: string };
    for (const item of items) expect(text).toContain(`| ${item.title} |`);
    expect(text).toContain("{= 3000 - (");
  });

  it.each(locales)("the answer that moves is a scene in %s", (locale) => {
    const [view] = parseMarkdown(replyTo(texts(locale), "orbits")).flatMap((b) =>
      b.kind === "code" ? [readView(b)] : [],
    );
    if (view?.state !== "ready" || view.view.name !== "scene") throw new Error("not a scene");
    const { bodies } = view.view.data;
    expect(bodies!.map((b) => b.label)).toEqual(["sun", "earth", "moon"].map((k) => texts(locale).orbits[k]));
    // The year ends where it began.
    const path = bodies![1]!.path!;
    expect(path.at(-1)).toEqual(path[0]);
  });

  it.each(locales.filter((code) => code !== "en"))("go to %s and back", (locale) => {
    const other = texts(locale);
    const say = translator(spoken("en"), spoken(locale));
    for (const [name, request] of Object.entries(en.requests)) {
      const shown = inLanguage(request, en, other);
      expect(shown).not.toBe(request);
      expect(inLanguage(shown, other, en)).toBe(request);
      expect(say(replyTo(en, name))).toBe(replyTo(other, name));
      expect(say(titleFrom(request))).toBe(titleFrom(shown));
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

  it("say what the steps did as the server does", () => {
    const steps = (locale: string) =>
      JSON.parse(readFileSync(join(root, `crates/agent/messages/${locale}.json`), "utf8")) as Record<
        string,
        string
      >;
    const [from, to] = [steps("en"), steps("fr")];
    const say = translator({ ...spoken("en"), steps: from }, { ...spoken("fr"), steps: to });
    const key = (english: string) => Object.keys(from).find((k) => from[k] === english)!;
    const looked = "Looked at {n} task(s).";
    expect(say("Looked at 6 task(s).")).toBe(to[key(looked)]!.replace("{n}", "6"));
    const [id, title] = Object.entries(fiction("en").tasks!)[0]!;
    const updated = Object.keys(from).find((k) => /^Updated the task “\{\w+\}”\.$/.test(from[k]!))!;
    expect(say(`Updated the task “${title as string}”.`)).toBe(
      to[updated]!.replace(/\{\w+\}/, fiction("fr").tasks![id] as string),
    );
    expect(say("Sam Rivera")).toBe("Sam Rivera");
  });

  it("leave a text they do not know as it is", () => {
    expect(inLanguage("Book a flight", en, texts("fr"))).toBe("Book a flight");
    const say = translator(spoken("en"), spoken("fr"));
    expect(say("Done.")).toBe("Done.");
    expect(say("Sam Rivera")).toBe("Sam Rivera");
    expect(say("Updated the task “Feed the cat”.")).toBe("Updated the task “Feed the cat”.");
  });
});
