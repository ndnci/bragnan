import { parseMarkdown, type Block, type Inline } from "@bragnan/client";
import { linkAlone, mayPlay } from "@bragnan/client/media";
import { useTranslations } from "next-intl";
import dynamic from "next/dynamic";
import {
  createContext,
  Fragment,
  memo,
  useContext,
  useMemo,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import { CodeBlock } from "./answer/CodeBlock";
import { Filled } from "./answer/context";
import { FilePicture } from "./answer/FilePicture";
import { Formula } from "./answer/Formula";
import { Notes } from "./answer/notes";
import { Outside } from "./answer/outside";
import { Viewer } from "./pictures/Viewer";
import { routeOf } from "@/lib/routes";
import { useUi } from "@/lib/store";

const ViewBlock = dynamic(() => import("./answer/ViewBlock").then((m) => m.ViewBlock));
const MediaLink = dynamic(() => import("./answer/views/Media").then((m) => m.MediaLink));

/** How many views this text is inside of; null where views are plain code. */
const Views = createContext<number | null>(null);
/** Tabs in a card in tabs: past this, what is written is shown as it is. */
const MAX_VIEWS = 3;

/**
 * Markdown written by others (an answer, an app's README, its changelog) as React elements, never
 * HTML: the tree comes from `@bragnan/client`, which the phone reads too. `wrapped`: the lines of
 * the source were wrapped by hand, so a line break in a paragraph is a space. `views`: an answer of the assistant, whose
 * blocks named `view:…` are drawn (ADR-0093). `writing`: more of it comes, so that a block left open is
 * waited for; an answer that was cut shows what was written.
 */
export function Markdown({
  source,
  className,
  wrapped = false,
  views = false,
  writing = false,
}: {
  source: string;
  className?: string;
  wrapped?: boolean;
  views?: boolean;
  writing?: boolean;
}) {
  const inside = useContext(Views);
  const notes = useContext(Notes) !== null;
  const blocks = useMemo(
    () => parseMarkdown(source, { breaks: !wrapped, app: views, whole: !writing, notes }),
    [source, wrapped, views, writing, notes],
  );
  return (
    <Views.Provider value={views ? (inside ?? -1) + 1 : null}>
      <div dir="auto" className={className ? `markdown ${className}` : "markdown"}>
        <Blocks blocks={blocks} />
      </div>
    </Views.Provider>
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

/** The same thing written: what `parseMarkdown` makes is plain values, lists and objects. */
function same(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== "object" || typeof b !== "object" || !a || !b) return false;
  const [was, now] = [Object.entries(a), b as Record<string, unknown>];
  return was.length === Object.keys(b).length && was.every(([k, v]) => k in b && same(v, now[k]));
}

/**
 * One block. An answer being written is read again at each new word: what is already there is not
 * drawn again, or a long one would keep the page busy.
 */
const Shown = memo(ShownBlock, (a, b) => same(a.block, b.block));

function ShownBlock({ block }: { block: Block }) {
  switch (block.kind) {
    case "heading": {
      // The page around already has its title: the headings of the text sit below it.
      const Tag = (["h3", "h3", "h4", "h5", "h6", "h6"] as const)[block.level - 1] ?? "h6";
      return <Tag>{words(block.content)}</Tag>;
    }
    case "paragraph":
      return <Paragraph block={block} />;
    case "quote":
      return (
        <blockquote>
          <Blocks blocks={block.blocks} />
        </blockquote>
      );
    case "code":
      return <Code block={block} />;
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

/** In an answer, a link to a video or a sound alone on its line plays there (ADR-0180). */
function Paragraph({ block }: { block: Extract<Block, { kind: "paragraph" }> }) {
  const depth = useContext(Views);
  // Without an account, nobody says what this instance offers.
  const plays = !useContext(Outside) && depth !== null && depth < MAX_VIEWS;
  const alone = useMemo(() => (plays ? linkAlone(block) : null), [plays, block]);
  const written = <p>{words(block.content)}</p>;
  if (!alone || !mayPlay(alone.url)) return written;
  return <MediaLink {...alone} instead={written} />;
}

function Code({ block }: { block: Extract<Block, { kind: "code" }> }) {
  const depth = useContext(Views);
  const code = <CodeBlock text={block.text} lang={block.lang} closed={block.closed} />;
  if (depth === null || depth >= MAX_VIEWS || !block.lang.startsWith("view:")) return code;
  return <ViewBlock block={block} instead={code} />;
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

/** One line of an answer with its marks, where a paragraph would be too much. */
export function Words({ content }: { content: Inline[] }) {
  return words(content);
}

/** In an answer, what is between `{=` and `}` is a formula; elsewhere it is text like any other. */
function Written({ text }: { text: string }) {
  return useContext(Views) === null ? text : <Filled text={text} />;
}

function words(content: Inline[]): ReactNode {
  return content.map((token, i) => {
    switch (token.kind) {
      case "text":
        return token.text.includes("{=") ? <Written key={i} text={token.text} /> : token.text;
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
        return <Enlargeable key={i} file={token.file} alt={token.alt} />;
      case "note":
        return <NoteLink key={i} name={token.name} label={token.label} />;
      case "link":
        if (token.href.startsWith("/"))
          return (
            <AppLink key={i} href={token.href}>
              {words(token.content)}
            </AppLink>
          );
        return (
          <a key={i} href={token.href} target="_blank" rel="noopener noreferrer nofollow">
            {words(token.content)}
          </a>
        );
    }
  });
}

/** A picture of Files among the words: one press shows it as large as the window. */
function Enlargeable({ file, alt }: { file: string; alt: string }) {
  const [at, setAt] = useState<number | null>(null);
  return (
    <>
      <FilePicture id={file} alt={alt} onOpen={() => setAt(0)} />
      <Viewer pictures={[{ file, caption: alt || undefined }]} at={at} onAt={setAt} />
    </>
  );
}

/** Another file named in a note. One that is not written yet looks like it, and pressing it offers to write it. */
function NoteLink({ name, label }: { name: string; label: string }) {
  const notes = useContext(Notes);
  const t = useTranslations("files.linked");
  if (!notes) return label;
  const id = notes.at(name);
  const follow = (e: MouseEvent) => {
    if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    e.preventDefault();
    notes.follow(name);
  };
  if (id)
    return (
      <a href={`/files/${id}`} onClick={follow}>
        {label}
      </a>
    );
  return (
    <button
      type="button"
      className="markdown-note"
      data-missing={id === null || undefined}
      title={id === null ? t("missing") : undefined}
      onClick={follow}
    >
      {label}
    </button>
  );
}

/** A screen of the app named in an answer: it opens here, or in a tab of its own as any link does. */
function AppLink({ href, children }: { href: string; children: ReactNode }) {
  const go = useUi((s) => s.go);
  // The screens of the account are not those of who reads a shared answer.
  if (useContext(Outside)) return children;
  return (
    <a
      href={href}
      onClick={(e) => {
        const route = routeOf(href);
        if (!route || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
        e.preventDefault();
        go(route);
      }}
    >
      {children}
    </a>
  );
}
