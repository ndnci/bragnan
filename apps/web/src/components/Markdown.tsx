import { parseMarkdown, type Block, type Inline } from "@bragnan/client";
import { useTranslations } from "next-intl";
import { Fragment, useMemo, type ReactNode } from "react";
import { CodeBlock } from "./answer/CodeBlock";
import { FilePicture } from "./answer/FilePicture";
import { Formula } from "./answer/Formula";

/**
 * Markdown written by others (an answer, an app's README, its changelog) as React elements, never
 * HTML: the tree comes from `@bragnan/client`, which the phone reads too. `wrapped`: the lines of
 * the source were wrapped by hand, so a line break in a paragraph is a space.
 */
export function Markdown({
  source,
  className,
  wrapped = false,
}: {
  source: string;
  className?: string;
  wrapped?: boolean;
}) {
  const blocks = useMemo(() => parseMarkdown(source, { breaks: !wrapped }), [source, wrapped]);
  return (
    <div dir="auto" className={className ? `markdown ${className}` : "markdown"}>
      <Blocks blocks={blocks} />
    </div>
  );
}

function Blocks({ blocks, tight = false }: { blocks: Block[]; tight?: boolean }) {
  return blocks.map((block, i) => (
    <Fragment key={i}>
      {/* The only paragraph of a list item is its words: no space of its own. */}
      {tight && block.kind === "paragraph" ? words(block.content) : <Shown block={block} />}
    </Fragment>
  ));
}

function Shown({ block }: { block: Block }) {
  switch (block.kind) {
    case "heading": {
      // The page around already has its title: the headings of the text sit below it.
      const Tag = (["h3", "h3", "h4", "h5", "h6", "h6"] as const)[block.level - 1] ?? "h6";
      return <Tag>{words(block.content)}</Tag>;
    }
    case "paragraph":
      return <p>{words(block.content)}</p>;
    case "quote":
      return (
        <blockquote>
          <Blocks blocks={block.blocks} />
        </blockquote>
      );
    case "code":
      return <CodeBlock text={block.text} lang={block.lang} closed={block.closed} />;
    case "math":
      return <Formula text={block.text} block />;
    case "rule":
      return <hr />;
    case "table":
      return <Table table={block} />;
    case "list": {
      const items = block.items.map((item, i) => (
        <li key={i} className={item.checked === undefined ? undefined : "markdown-task"}>
          {item.checked !== undefined && <Ticked on={item.checked} />}
          {/* Beside a box, the words and what is under them stay in one column. */}
          {item.checked === undefined ? (
            <Blocks blocks={item.blocks} tight={item.blocks[1]?.kind !== "paragraph"} />
          ) : (
            <div>
              <Blocks blocks={item.blocks} tight={item.blocks[1]?.kind !== "paragraph"} />
            </div>
          )}
        </li>
      ));
      return block.ordered ? <ol start={block.start}>{items}</ol> : <ul>{items}</ul>;
    }
  }
}

function Ticked({ on }: { on: boolean }) {
  const t = useTranslations("answer");
  return (
    <span
      role="img"
      aria-label={t(on ? "ticked" : "notTicked")}
      className="markdown-box"
      data-on={on || undefined}
    />
  );
}

/** Wider than the page, it scrolls sideways by itself, with the keyboard too. */
function Table({ table }: { table: Extract<Block, { kind: "table" }> }) {
  const t = useTranslations("answer");
  const side = (c: number) => (table.align[c] ? { textAlign: table.align[c] } : undefined);
  return (
    <div className="markdown-table" role="group" aria-label={t("table")} tabIndex={0}>
      <table>
        <thead>
          <tr>
            {table.head.map((cell, c) => (
              <th key={c} scope="col" style={side(c)}>
                {words(cell)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {table.rows.map((row, r) => (
            <tr key={r}>
              {row.map((cell, c) => (
                <td key={c} style={side(c)}>
                  {words(cell)}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function words(content: Inline[]): ReactNode {
  return content.map((token, i) => {
    switch (token.kind) {
      case "text":
        return token.text;
      case "break":
        return <br key={i} />;
      case "code":
        return <code key={i}>{token.text}</code>;
      case "math":
        return <Formula key={i} text={token.text} />;
      case "strong":
        return <strong key={i}>{words(token.content)}</strong>;
      case "em":
        return <em key={i}>{words(token.content)}</em>;
      case "strike":
        return <s key={i}>{words(token.content)}</s>;
      case "image":
        return <FilePicture key={i} id={token.file} alt={token.alt} />;
      case "link":
        return (
          <a key={i} href={token.href} target="_blank" rel="noopener noreferrer nofollow">
            {words(token.content)}
          </a>
        );
    }
  });
}
