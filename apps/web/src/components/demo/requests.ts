// The demo's recorded requests and replies are in English; the page shows them in its own language
// (ADR-0047). Each text is found by its English one, so a recording with another request still works.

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

/** The offline model's reply to a recorded request, in another language. */
export function replyInLanguage(content: string, from: DemoTexts, to: DemoTexts): string | undefined {
  const fill = (t: DemoTexts, name: string) => offlineReply(t, t.requests[name] ?? "");
  const name = Object.keys(from.requests).find((k) => fill(from, k) === content);
  return name && to.requests[name] ? fill(to, name) : undefined;
}

/** A step of a recorded plan, in another language. */
export function stepInLanguage<T extends { title?: unknown }>(step: T, from: DemoTexts, to: DemoTexts): T {
  const name = Object.keys(from.plan).find((k) => from.plan[k]!.title === step.title);
  return name && to.plan[name] ? { ...step, ...to.plan[name] } : step;
}
