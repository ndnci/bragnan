// The demo is recorded in English; the page shows it in its own language (ADR-0047): the requests
// and their replies, and everything the fictional account holds (packages/i18n/messages/demo). Each
// text is found by its English one, so a recording with another text still works.

export interface DemoTexts {
  /** The requests the recorder sends (apps/web/screenshots/readme.spec.ts), by name. */
  requests: Record<string, string>;
  /** The steps the first of them goes through, in order. */
  plan: Record<string, { title: string; about: string }>;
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

/** The texts of the fictional account (packages/i18n/messages/demo), by what they are about. */
export interface Fiction {
  documents: Record<string, { title: string; text: string }>;
  [subject: string]: Record<string, string | { title: string; text: string }>;
}

/** A document as it was added to the memory: its title, then its text. */
export const documentText = (d: { title: string; text: string }) => `# ${d.title}\n\n${d.text}`;

/** What one language of the demo says, each text by its name. */
function texts(demo: DemoTexts, fiction: Fiction): Map<string, string> {
  const all = new Map<string, string>();
  for (const [subject, things] of Object.entries(fiction)) {
    for (const [name, said] of Object.entries(things)) {
      const key = `${subject}.${name}`;
      if (typeof said === "string") all.set(key, said);
      else {
        all.set(`${key}.title`, said.title);
        all.set(key, documentText(said));
      }
    }
  }
  for (const [name, request] of Object.entries(demo.requests)) {
    all.set(`request.${name}`, request);
    all.set(`reply.${name}`, offlineReply(demo, request));
  }
  for (const [name, step] of Object.entries(demo.plan)) {
    all.set(`plan.${name}`, step.title);
    all.set(`plan.${name}.about`, step.about);
  }
  return all;
}

type Spoken = { demo: DemoTexts; fiction: Fiction };

/**
 * Everything the recording says, from one language to another: a whole text, or one quoted in a
 * sentence (“Renew the passport”). What the demo does not know, such as what a visitor wrote or a
 * person's name, stays as it is.
 */
export function translator(from: Spoken, to: Spoken): (text: string) => string {
  const said = texts(to.demo, to.fiction);
  const known = new Map<string, string>();
  for (const [name, text] of texts(from.demo, from.fiction)) known.set(text, said.get(name) ?? text);
  return (text) =>
    known.get(text) ??
    text.replace(/“([^”]+)”/g, (whole, quoted: string) => `“${known.get(quoted) ?? quoted}”`);
}
