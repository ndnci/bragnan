// The demo is recorded in English; the page shows it in its own language (ADR-0047): the requests
// and their replies, and everything the fictional account holds (packages/i18n/messages/demo). Each
// text is found by its English one, so a recording with another text still works.

import { capital } from "@bragnan/client/capital";

export interface DemoTexts {
  /** The requests the recorder sends (apps/web/screenshots/readme.spec.ts), by name. */
  requests: Record<string, string>;
  /** The steps the first of them goes through, in order. */
  plan: Record<string, { title: string; about: string }>;
  /** The words of the answer that shows what an answer can hold (ADR-0093). */
  budget: Record<string, string>;
  /** The words of the answer that shows a 3D scene (ADR-0112). */
  orbits: Record<string, string>;
  /** The words of the answer whose quantities fill a document to keep (ADR-0122). */
  plants: Record<string, string>;
  /** What the offline model replies (crates/providers/src/fake.rs), around `{request}`. */
  offlineReply: string;
}

const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

/** A text of one language in another, or the text itself when the demo does not know it. */
export function inLanguage(text: string, from: DemoTexts, to: DemoTexts): string {
  const name = Object.keys(from.requests).find((k) => same(from.requests[k]!, text));
  return (name && to.requests[name]) ?? text;
}

/** The offline model's reply to a request, as it writes it: text, so its arrow is a character. */
export function offlineReply(texts: DemoTexts, request: string): string {
  return texts.offlineReply.replace("<arrow></arrow>", "→").replace("{request}", request);
}

const view = (name: string, data: object) => `\`\`\`view:${name}\n${JSON.stringify(data, null, 1)}\n\`\`\``;

const bold = (text: string) => text.replace(/<\/?b>/g, "**");

/** An answer people can play with: what the fictional trip costs, for how many and how long. */
function budgetAnswer({ budget: t }: DemoTexts): string {
  const unit = "EUR";
  const costs: [string, string][] = [
    [t.trains!, "people * 68"],
    [t.rooms!, "ceil(people / 2) * nights * night"],
    [t.meals!, "people * nights * 32"],
    [t.visits!, "people * nights * 9"],
  ];
  const all = costs.map(([, formula]) => formula).join(" + ");
  const hotels = [
    { label: t.alfama!, value: 72 },
    { label: t.baixa!, value: 95 },
  ];
  return [
    bold(t.intro!).replace("{each}", `{= (${all}) / people | ${unit}}`),
    view("controls", {
      inputs: [
        { name: "people", label: t.people, type: "slider", value: 2, min: 1, max: 6, step: 1 },
        { name: "nights", label: t.nights, type: "slider", value: 4, min: 1, max: 10, step: 1 },
        { name: "night", label: t.hotel, type: "select", value: 72, options: hotels },
      ],
    }),
    view("stats", {
      items: [
        { label: t.total, value: `= ${all}`, unit },
        { label: t.each, value: `= (${all}) / people`, unit },
      ],
    }),
    view("chart", {
      type: "donut",
      title: t.chart,
      labels: costs.map(([label]) => label),
      series: [{ values: costs.map(([, formula]) => `= ${formula}`) }],
      unit,
    }),
    view("table", {
      columns: [{ label: t.what }, { label: t.cost, type: "bar", unit }],
      rows: costs.map(([label, formula]) => [label, `= ${formula}`]),
      total: true,
    }),
    view("chart", {
      type: "bar",
      title: t.sharing,
      x: { label: t.people },
      labels: [1, 2, 3, 4, 5, 6],
      series: [{ name: t.each, formula: `68 + ceil(x / 2) / x * nights * night + nights * 41` }],
      unit,
    }),
    view("choices", { question: t.question, options: hotels.map(({ label }) => ({ label })) }),
  ].join("\n\n");
}

/** An answer that moves: a year of the Earth and the Moon around the Sun, in 3D. */
function orbitsAnswer({ orbits: t }: DemoTexts): string {
  const frames = 300;
  const thousandth = (n: number) => Math.round(n * 1000) / 1000;
  /** Where something is that goes round, `turns` times in the year, at `far` from the middle. */
  const round = (i: number, turns: number, far: number) => {
    const angle = (i / (frames - 1)) * turns * 2 * Math.PI;
    return [Math.cos(angle) * far, Math.sin(angle) * far] as const;
  };
  const path = (place: (i: number) => readonly [number, number]) =>
    Array.from({ length: frames }, (_, i) => [...place(i).map(thousandth), 0]);
  const earth = (i: number) => round(i, 1, 4);
  const moon = (i: number) => {
    const [[x, y], [dx, dy]] = [earth(i), round(i, 12.4, 0.95)];
    return [x + dx, y + dy] as const;
  };
  const scene = {
    title: t.title,
    fps: 25,
    bodies: [
      { shape: "sphere", size: [1.1], color: "#f5b32f", label: t.sun },
      { shape: "sphere", size: [0.45], color: "#3f7fd6", label: t.earth, path: path(earth) },
      { shape: "sphere", size: [0.16], color: "#b9b6c6", label: t.moon, path: path(moon) },
    ],
  };
  // On one line: one number per line would make hundreds of them.
  return [t.intro!, `\`\`\`view:scene\n${JSON.stringify(scene)}\n\`\`\``, bold(t.scale!)].join("\n\n");
}

/** What to buy, how many of each, and the order that follows: a page to save as a PDF. */
function plantsAnswer({ plants: t }: DemoTexts): string {
  const unit = "EUR";
  const plants = [
    { name: "lavender", price: 6.5, value: 8 },
    { name: "rosemary", price: 7.9, value: 3 },
    { name: "thyme", price: 4.2, value: 12 },
  ];
  const all = plants.map(({ name, price }) => `${name} * ${price}`).join(" + ");
  const rows = plants.map(
    ({ name, price }) =>
      `| ${t[name]} | {= ${name}} | {= ${price} | ${unit}} | {= ${name} * ${price} | ${unit}} |`,
  );
  return [
    t.intro!,
    view("cards", {
      title: t.title,
      items: plants.map(({ name, price, value }) => ({
        title: t[name],
        text: t[`${name}About`],
        badge: t.badge,
        tone: "good",
        facts: [{ label: t.price, value: `{= ${price} | ${unit}}` }],
        quantity: { name, value, min: 0, max: 40 },
      })),
      total: { label: t.total, value: `= ${all}`, unit },
    }),
    view("document", {
      title: t.order,
      text: [
        `| ${t.plant} | ${t.many} | ${t.price} | ${t.cost} |`,
        "| --- | ---: | ---: | ---: |",
        ...rows,
        "",
        `**${t.total}: {= ${all} | ${unit}}**`,
        "",
        bold(t.left!).replace("{left}", `{= 3000 - (${all}) | ${unit}}`),
      ].join("\n"),
    }),
  ].join("\n\n");
}

const ANSWERS: Record<string, (texts: DemoTexts) => string> = {
  budget: budgetAnswer,
  orbits: orbitsAnswer,
  plants: plantsAnswer,
};

/** The demo's answer to one of its requests. */
export const replyTo = (texts: DemoTexts, name: string): string =>
  ANSWERS[name]?.(texts) ?? offlineReply(texts, texts.requests[name]!);

/** The texts of the fictional account (packages/i18n/messages/demo), by what they are about. */
export interface Fiction {
  documents: Record<string, { title: string; text: string }>;
  [subject: string]: Record<string, string | { title: string; text: string }>;
}

/** A document as it was added to the memory: its title, then its text. */
export const documentText = (d: { title: string; text: string }) => `# ${d.title}\n\n${d.text}`;

/** A title from the first words, as the server makes one (crates/memory/src/contexts.rs). */
export function titleFrom(text: string): string {
  const words = text
    .split(/\s+/)
    .map((w) => w.replace(/^[^\p{L}\p{N}'-]+|[^\p{L}\p{N}'-]+$/gu, ""))
    .filter(Boolean)
    .slice(0, 7)
    .join(" ");
  return capital(words);
}

const HOLE = /\{(\w+)\}/g;
/** A note names the data of its page with two braces; the catalogs write one, as for all that fills a text. */
export const namesData = (text: string): string => text.replace(HOLE, "{{$1}}");

/** What one language of the demo says, each text by its name. */
function texts(demo: DemoTexts, fiction: Fiction): Map<string, string> {
  const all = new Map<string, string>();
  for (const [subject, things] of Object.entries(fiction)) {
    for (const [name, said] of Object.entries(things)) {
      const key = `${subject}.${name}`;
      if (typeof said === "string") all.set(key, subject === "pages" ? namesData(said) : said);
      else {
        all.set(`${key}.title`, said.title);
        all.set(key, documentText(said));
        // The same document in Files.
        all.set(`${key}.file`, `${said.title}.md`);
      }
    }
  }
  for (const [name, request] of Object.entries(demo.requests)) {
    all.set(`request.${name}`, request);
    // The card of a request whose topic has no title of its own.
    all.set(`request.${name}.title`, titleFrom(request));
    all.set(`reply.${name}`, replyTo(demo, name));
  }
  for (const [name, step] of Object.entries(demo.plan)) {
    all.set(`plan.${name}`, step.title);
    all.set(`plan.${name}.about`, step.about);
  }
  return all;
}

/** What one language of the demo says. `steps` is what the tools say they did (crates/agent/messages, ADR-0254). */
type Spoken = { demo: DemoTexts; fiction: Fiction; steps?: Record<string, string> };

const literal = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** What a step says (“Looked at 6 task(s).”) in the other language, what fills its holes said by `say`. */
function stepsIn(
  from: Record<string, string>,
  to: Record<string, string>,
  say: (text: string) => string,
): (text: string) => string | undefined {
  const sentences = Object.entries(from)
    .map(([key, english]) => ({
      words: english.replace(HOLE, "").replace(/[^\p{L}]/gu, "").length,
      key,
      english,
    }))
    // A sentence that is little more than its holes would be found in anything.
    .filter(({ words, key }) => words >= 5 && to[key])
    .sort((a, b) => b.words - a.words)
    .map(({ key, english }) => {
      const holes = [...english.matchAll(HOLE)].map((m) => m[1]!);
      const parts = english.split(/\{\w+\}/).map(literal);
      return { said: to[key]!, holes, shape: new RegExp(`^${parts.join("(.+?)")}$`, "su") };
    });
  return (text) => {
    for (const { said, holes, shape } of sentences) {
      const found = shape.exec(text);
      if (!found) continue;
      const filled = new Map(holes.map((name, i) => [name, say(found[i + 1]!)]));
      return said.replace(HOLE, (hole, name: string) => filled.get(name) ?? hole);
    }
    return undefined;
  };
}

/**
 * Everything the recording says, from one language to another: a whole text, or one quoted in a
 * sentence (“Renew the passport”), or after what is done to it (“Delete a task: Renew the passport”). What the demo does not know, such as what a visitor wrote or a
 * person's name, stays as it is.
 */
export function translator(from: Spoken, to: Spoken): (text: string) => string {
  const said = texts(to.demo, to.fiction);
  const known = new Map<string, string>();
  for (const [name, text] of texts(from.demo, from.fiction)) known.set(text, said.get(name) ?? text);
  /** `Delete a task: Renew the passport`: the action is named by the app, in its own words. */
  const after = (text: string) => {
    const at = text.indexOf(": ") + 2;
    const about = at > 2 ? known.get(text.slice(at)) : undefined;
    return about === undefined ? undefined : text.slice(0, at) + about;
  };
  const step = stepsIn(from.steps ?? {}, to.steps ?? {}, (text) => known.get(text) ?? text);
  return (text) =>
    known.get(text) ??
    step(text) ??
    after(text) ??
    text.replace(/“([^”]+)”/g, (whole, quoted: string) => `“${known.get(quoted) ?? quoted}”`);
}
