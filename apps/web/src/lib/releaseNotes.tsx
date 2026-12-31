import { Fragment, type ReactNode } from "react";

/**
 * The notes of a release, from its section of CHANGELOG.md: `###` headings, `-` items (a line that
 * starts with spaces continues the item above), paragraphs, and inside them `**bold**`, `` `code` ``
 * and `[text](https://…)`. Built from React elements only: nothing in the notes is read as HTML.
 */
export type Block =
  { kind: "heading"; text: string } | { kind: "list"; items: string[] } | { kind: "paragraph"; text: string };

export function parseNotes(notes: string): Block[] {
  const blocks: Block[] = [];
  for (const raw of notes.replace(/\r\n/g, "\n").split("\n")) {
    const line = raw.trimEnd();
    const last = blocks.at(-1);
    if (!line.trim()) {
      if (last?.kind === "paragraph") blocks.push({ kind: "paragraph", text: "" });
      continue;
    }
    const heading = /^#{1,6}\s+(.*)$/.exec(line);
    if (heading) {
      blocks.push({ kind: "heading", text: heading[1] ?? "" });
      continue;
    }
    const item = /^[-*]\s+(.*)$/.exec(line);
    if (item) {
      if (last?.kind === "list") last.items.push(item[1] ?? "");
      else blocks.push({ kind: "list", items: [item[1] ?? ""] });
      continue;
    }
    if (/^\s/.test(raw) && last?.kind === "list") {
      last.items[last.items.length - 1] += ` ${line.trim()}`;
      continue;
    }
    if (last?.kind === "paragraph" && last.text) last.text += ` ${line.trim()}`;
    else if (last?.kind === "paragraph") last.text = line.trim();
    else blocks.push({ kind: "paragraph", text: line.trim() });
  }
  return blocks.filter((b) => b.kind !== "paragraph" || b.text);
}

const inline = /(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\(https:\/\/[^)\s]+\))/g;

export function renderInline(text: string): ReactNode[] {
  return text.split(inline).map((part, i) => {
    if (part.startsWith("**") && part.endsWith("**")) return <b key={i}>{part.slice(2, -2)}</b>;
    if (part.startsWith("`") && part.endsWith("`"))
      return (
        <code key={i} className="rounded bg-surface px-1 font-mono text-xs">
          {part.slice(1, -1)}
        </code>
      );
    const link = /^\[([^\]]+)\]\((https:\/\/[^)\s]+)\)$/.exec(part);
    if (link)
      return (
        <a key={i} href={link[2]} target="_blank" rel="noopener noreferrer" className="underline">
          {link[1]}
        </a>
      );
    return <Fragment key={i}>{part}</Fragment>;
  });
}

/** How many items the lists of the notes have: a picture says which one it goes with (ADR-0279). */
export const itemsOf = (notes: string) =>
  parseNotes(notes).reduce((n, b) => n + (b.kind === "list" ? b.items.length : 0), 0);

export function ReleaseNotes({
  notes,
  under,
}: {
  notes: string;
  /** What goes under an item, counted from 0 over all the lists: its pictures. */
  under?: (item: number) => ReactNode;
}) {
  const blocks = parseNotes(notes);
  /** The first item of each list. */
  const from = blocks.map((_, i) =>
    blocks.slice(0, i).reduce((n, b) => n + (b.kind === "list" ? b.items.length : 0), 0),
  );
  return (
    <div className="flex flex-col gap-2 text-sm">
      {blocks.map((b, i) =>
        b.kind === "heading" ? (
          <h4 key={i} className="m-0 mt-1 text-sm font-semibold">
            {renderInline(b.text)}
          </h4>
        ) : b.kind === "list" ? (
          <ul key={i} className="m-0 flex list-disc flex-col gap-1 ps-5">
            {b.items.map((it, j) => (
              <li key={j}>
                {renderInline(it)}
                {under?.((from[i] ?? 0) + j)}
              </li>
            ))}
          </ul>
        ) : (
          <p key={i} className="m-0">
            {renderInline(b.text)}
          </p>
        ),
      )}
    </div>
  );
}
