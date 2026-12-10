/** What the extension sends, built from what the page gave and what the person chose. */

/** What was read from the page (or from the context menu when the page cannot be read). */
export interface PageCapture {
  url: string;
  title: string;
  selection: string;
  text: string;
  /** The page could be read: without it only the address (and a menu selection) is known. */
  readable: boolean;
}

export interface Choices {
  selection: boolean;
  text: boolean;
  screenshot: boolean;
}

export interface ClipBody {
  url: string;
  title?: string;
  selection?: string;
  text?: string;
  screenshot?: string;
  note?: string;
  workspace_id?: string;
  ask: boolean;
}

/** The server's limits (crates/api/src/routes/clips.rs). */
export const LIMITS = { title: 500, selection: 100_000, text: 1_000_000, note: 4000 };

/** Only web pages can be shared: the server refuses other schemes. */
export function shareable(url: string): boolean {
  try {
    const u = new URL(url);
    return (u.protocol === "https:" || u.protocol === "http:") && !u.username && !u.password;
  } catch {
    return false;
  }
}

/** The match pattern that lets the extension reach an instance, and nothing else. */
export function originPattern(instanceUrl: string): string {
  const u = new URL(instanceUrl);
  return `${u.protocol}//${u.host}/*`;
}

/** The selection when there is one, else the page's text; never a screenshot unless asked. */
export function defaultChoices(page: PageCapture): Choices {
  const selected = page.selection.trim() !== "";
  return { selection: selected, text: !selected && page.text.trim() !== "", screenshot: false };
}

function cut(s: string, max: number): string | undefined {
  const t = s.trim();
  if (!t) return undefined;
  // Never split a surrogate pair at the limit.
  return Array.from(t).slice(0, max).join("");
}

export function clipBody(
  page: PageCapture,
  choices: Choices,
  opts: { screenshot?: string; note: string; workspaceId?: string; ask: boolean },
): ClipBody {
  return {
    url: page.url,
    title: cut(page.title, LIMITS.title),
    selection: choices.selection ? cut(page.selection, LIMITS.selection) : undefined,
    text: choices.text ? cut(page.text, LIMITS.text) : undefined,
    screenshot: choices.screenshot ? opts.screenshot : undefined,
    note: cut(opts.note, LIMITS.note),
    workspace_id: opts.workspaceId,
    ask: opts.ask,
  };
}
