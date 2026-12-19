import type { ReactNode } from "react";

/**
 * A small Markdown reader for text written by others (an app's README, its changelog). It builds
 * React elements, never HTML: raw HTML shows as text, pictures show as their link, and only
 * http(s) links are links. Enough for headings, paragraphs, lists, quotes, code, emphasis and links.
 */
export type Block =
  | { kind: "heading"; level: number; text: string }
  | { kind: "paragraph"; text: string }
  | { kind: "list"; ordered: boolean; items: string[] }
  | { kind: "quote"; text: string }
  | { kind: "code"; text: string }
  | { kind: "rule" };

export function parseBlocks(source: string): Block[] {
  const lines = source.replace(/\r\n?/g, "\n").split("\n");
  const blocks: Block[] = [];
  let i = 0;
  const isList = (l: string) => /^\s*([-*+]|\d+[.)])\s+/.test(l);
  const special = (l: string) =>
    /^#{1,6}\s/.test(l) ||
    /^```/.test(l) ||
    /^>\s?/.test(l) ||
    isList(l) ||
    /^\s*([-*_])(\s*\1){2,}\s*$/.test(l);
  while (i < lines.length) {
    const line = lines[i]!;
    if (line.trim() === "") {
      i++;
      continue;
    }
    if (/^```/.test(line)) {
      const body: string[] = [];
      i++;
      while (i < lines.length && !/^```/.test(lines[i]!)) body.push(lines[i++]!);
      i++;
      blocks.push({ kind: "code", text: body.join("\n") });
      continue;
    }
    const heading = /^(#{1,6})\s+(.*?)\s*#*\s*$/.exec(line);
    if (heading) {
      blocks.push({ kind: "heading", level: heading[1]!.length, text: heading[2]! });
      i++;
      continue;
    }
    if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
      blocks.push({ kind: "rule" });
      i++;
      continue;
    }
    if (/^>\s?/.test(line)) {
      const body: string[] = [];
      while (i < lines.length && /^>\s?/.test(lines[i]!)) body.push(lines[i++]!.replace(/^>\s?/, ""));
      blocks.push({ kind: "quote", text: body.join(" ") });
      continue;
    }
    if (isList(line)) {
      const ordered = /^\s*\d+[.)]\s+/.test(line);
      const items: string[] = [];
      while (i < lines.length && lines[i]!.trim() !== "") {
        const l = lines[i]!;
        if (isList(l)) items.push(l.replace(/^\s*([-*+]|\d+[.)])\s+/, ""));
        else if (items.length > 0) items[items.length - 1] += ` ${l.trim()}`;
        i++;
      }
      blocks.push({ kind: "list", ordered, items });
      continue;
    }
    const body: string[] = [];
    while (i < lines.length && lines[i]!.trim() !== "" && !(body.length > 0 && special(lines[i]!)))
      body.push(lines[i++]!.trim());
    blocks.push({ kind: "paragraph", text: body.join(" ") });
  }
  return blocks;
}

/** Inline code, links, bold and italic; anything else is text. */
export function inline(text: string, key = "i"): ReactNode[] {
  const out: ReactNode[] = [];
  const pattern =
    /(`[^`]+`)|(!?\[([^\]]*)\]\(([^)\s]+)\))|(\*\*[^*]+\*\*|__[^_]+__)|(\*[^*\s][^*]*\*|_[^_\s][^_]*_)/g;
  let last = 0;
  let n = 0;
  for (let m = pattern.exec(text); m; m = pattern.exec(text)) {
    if (m.index > last) out.push(text.slice(last, m.index));
    const k = `${key}-${n++}`;
    if (m[1]) out.push(<code key={k}>{m[1].slice(1, -1)}</code>);
    else if (m[2]) {
      const label = m[3] ?? "";
      const href = m[4] ?? "";
      const safe = /^https?:\/\//i.test(href);
      if (m[2].startsWith("!") || !safe) out.push(label || href);
      else
        out.push(
          <a key={k} href={href} target="_blank" rel="noopener noreferrer nofollow">
            {inline(label, k)}
          </a>,
        );
    } else if (m[5]) out.push(<strong key={k}>{inline(m[5].slice(2, -2), k)}</strong>);
    else if (m[6]) out.push(<em key={k}>{inline(m[6].slice(1, -1), k)}</em>);
    last = m.index + m[0].length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

/** Markdown written by others, as React elements. */
export function Markdown({ source, className }: { source: string; className?: string }) {
  return (
    <div dir="auto" className={className ? `markdown ${className}` : "markdown"}>
      {parseBlocks(source).map((b, i) => {
        const k = `b${i}`;
        switch (b.kind) {
          case "heading": {
            // The page around already has its title: the README's headings sit below it.
            const Tag = (["h3", "h3", "h4", "h5", "h6", "h6"] as const)[b.level - 1] ?? "h6";
            return <Tag key={k}>{inline(b.text, k)}</Tag>;
          }
          case "paragraph":
            return <p key={k}>{inline(b.text, k)}</p>;
          case "quote":
            return <blockquote key={k}>{inline(b.text, k)}</blockquote>;
          case "code":
            return (
              <pre key={k}>
                <code>{b.text}</code>
              </pre>
            );
          case "rule":
            return <hr key={k} />;
          case "list": {
            const items = b.items.map((it, j) => <li key={`${k}-${j}`}>{inline(it, `${k}-${j}`)}</li>);
            return b.ordered ? <ol key={k}>{items}</ol> : <ul key={k}>{items}</ul>;
          }
        }
      })}
    </div>
  );
}
