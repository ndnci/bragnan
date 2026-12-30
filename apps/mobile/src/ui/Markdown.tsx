/**
 * An answer drawn with native views. It is read by the same reader as on the web
 * (`@bragnan/client`), so both say the same thing; only how it looks is decided here.
 */
import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { Linking, Pressable, ScrollView, StyleSheet, View, type TextStyle } from "react-native";
import * as Clipboard from "expo-clipboard";
import { useTranslations } from "use-intl";
import { inlineText, parseMarkdown, readableMath, type Block, type Inline } from "@bragnan/client";
import { highlight } from "@bragnan/client/highlight";
import { linkCards } from "@bragnan/client/links";
import { linkAlone, mayPlay } from "@bragnan/client/media";
import { Filled } from "./answer/context";
import { LinkCards } from "./answer/links";
import { MediaLink } from "./answer/Media";
import { ViewBlock } from "./answer/ViewBlock";
import { Enlargeable } from "./pictures";
import { useLayout } from "../layout";
import { useApp } from "../state";
import { MONO } from "./fonts";
import { useTheme, type Theme } from "./theme";
import { Text } from "@/ui/Text";

/** How many views this text is inside of. */
const Inside = createContext(-1);
/** Tabs in a card in tabs: past this, what is written is shown as it is. */
const MAX_VIEWS = 3;

/** An answer of the assistant, whose blocks named `view:…` are drawn (ADR-0093). */
export function Markdown({
  source,
  muted = false,
  writing = false,
}: {
  source: string;
  muted?: boolean;
  /** More of it comes: a block left open is waited for. */
  writing?: boolean;
}) {
  const inside = useContext(Inside);
  const { text, density } = useLayout().made as Record<string, string>;
  const fontSize = SIZES[text!]!;
  const lineHeight = Math.round(fontSize * LINES[density!]!);
  const reading = useMemo(() => ({ fontSize, lineHeight }), [fontSize, lineHeight]);
  const blocks = useMemo(() => parseMarkdown(source, { app: true, whole: !writing }), [source, writing]);
  return (
    <Inside.Provider value={inside + 1}>
      <Muted.Provider value={muted}>
        <Reading.Provider value={reading}>
          <View style={[styles.blocks, { gap: GAPS[density!] }]}>
            <Blocks blocks={blocks} />
          </View>
        </Reading.Provider>
      </Muted.Provider>
    </Inside.Provider>
  );
}

/** What the arrangement of the home screen says of reading (ADR-0259): the size of the words, and the room between them. */
const SIZES: Record<string, number> = { small: 14.5, usual: 16, large: 19 };
const LINES: Record<string, number> = { compact: 1.28, usual: 1.4375, airy: 1.7 };
const GAPS: Record<string, number> = { compact: 6, usual: 10, airy: 17 };
const Reading = createContext({ fontSize: 16, lineHeight: 23 });

/** Text beside something more important: smaller and paler. */
const Muted = createContext(false);

function Blocks({ blocks }: { blocks: Block[] }) {
  return blocks.map((block, i) => <OneBlock key={i} block={block} />);
}

function OneBlock({ block }: { block: Block }) {
  const theme = useTheme();
  const t = useTranslations("answer");
  switch (block.kind) {
    case "heading":
      return (
        <Text
          selectable
          accessibilityRole="header"
          style={[styles.heading, { color: theme.text, fontSize: block.level < 3 ? 19 : 17 }]}
        >
          <Words content={block.content} />
        </Text>
      );
    case "paragraph":
      return <PlayedOrWritten block={block} />;
    case "quote":
      return (
        <View style={[styles.quote, { borderColor: theme.accent }]}>
          <Blocks blocks={block.blocks} />
        </View>
      );
    case "code":
      return <CodeOrView block={block} />;
    case "math":
      return (
        <ScrollView horizontal>
          <Text selectable style={[styles.math, { color: theme.text }]}>
            {readableMath(block.text)}
          </Text>
        </ScrollView>
      );
    case "rule":
      return <View style={[styles.rule, { backgroundColor: theme.line }]} />;
    case "list":
      return <CardsOrWritten block={block} written={<List list={block} />} />;
    case "table":
      return <Table table={block} />;
  }
}

/** Links that come one after another are cards that say where each leads (ADR-0235). */
function CardsOrWritten({ block, written }: { block: Block; written: ReactNode }) {
  const depth = useContext(Inside);
  const cards = useMemo(() => (depth === 0 ? linkCards(block) : null), [depth, block]);
  return cards ? (
    <LinkCards cards={cards} instead={written} say={(content) => <Words content={content} />} />
  ) : (
    written
  );
}

function List({ list: block }: { list: Extract<Block, { kind: "list" }> }) {
  const theme = useTheme();
  const t = useTranslations("answer");
  return (
    <View style={styles.list}>
      {block.items.map((item, i) => (
        <View key={i} style={styles.item}>
          <Text
            style={[styles.text, styles.mark, { color: theme.muted }]}
            accessibilityLabel={
              item.checked === undefined ? undefined : t(item.checked ? "ticked" : "notTicked")
            }
          >
            {item.checked === undefined
              ? block.ordered
                ? `${block.start + i}.`
                : "•"
              : item.checked
                ? "☑"
                : "☐"}
          </Text>
          <View style={styles.itemBody}>
            <Blocks blocks={item.blocks} />
          </View>
        </View>
      ))}
    </View>
  );
}

function CodeOrView({ block }: { block: Extract<Block, { kind: "code" }> }) {
  const depth = useContext(Inside);
  const code = <Code text={block.text} lang={block.lang} closed={block.closed} />;
  if (depth >= MAX_VIEWS || !block.lang.startsWith("view:")) return code;
  return <ViewBlock block={block} instead={code} />;
}

/** A link to a video or a sound alone on its line plays there (ADR-0180). */
function PlayedOrWritten({ block }: { block: Extract<Block, { kind: "paragraph" }> }) {
  const plays = useContext(Inside) < MAX_VIEWS;
  const alone = useMemo(() => (plays ? linkAlone(block) : null), [plays, block]);
  const written = <Paragraph content={block.content} />;
  if (alone && mayPlay(alone.url)) return <MediaLink {...alone} instead={written} />;
  return <CardsOrWritten block={block} written={written} />;
}

/** Words, and the pictures among them: a picture cannot be inside a text, it goes under it. */
function Paragraph({ content }: { content: Inline[] }) {
  const theme = useTheme();
  const muted = useContext(Muted);
  const reading = useContext(Reading);
  const pictures = content.filter((c) => c.kind === "image");
  const words = content.filter((c) => c.kind !== "image");
  return (
    <>
      {words.some((c) => c.kind !== "break") && (
        <Text
          selectable
          style={[
            styles.text,
            reading,
            { color: theme.text },
            muted && [styles.small, { color: theme.muted }],
          ]}
        >
          <Words content={words} />
        </Text>
      )}
      {pictures.map((p, i) => (
        <Enlargeable key={i} file={p.file} alt={p.alt} />
      ))}
    </>
  );
}

/** The words of one line, with their marks and formulas, inside a `Text`. */
export function Words({ content }: { content: Inline[] }) {
  const theme = useTheme();
  // The screens of Bragnan an answer links to open on its site.
  const { session, demo } = useApp();
  const site = session?.instance.url.replace(/\/$/, "") ?? "";
  return content.map((c, i) => {
    switch (c.kind) {
      case "text":
        return c.text.includes("{=") ? <Filled key={i} text={c.text} /> : c.text;
      case "break":
        return "\n";
      case "image":
        return c.alt;
      case "math":
        return (
          <Text key={i} style={styles.inlineMath}>
            {readableMath(c.text)}
          </Text>
        );
      case "code":
        return (
          <Text key={i} style={[styles.inlineCode, { backgroundColor: theme.bg }]}>
            {c.text}
          </Text>
        );
      case "link":
        // The demo has no site.
        if (demo && c.href.startsWith("/")) return <Words key={i} content={c.content} />;
        return (
          <Text
            key={i}
            accessibilityRole="link"
            style={{ color: theme.accent, textDecorationLine: "underline" }}
            onPress={() =>
              void Linking.openURL(c.href.startsWith("/") ? `${site}${c.href}` : c.href).catch(
                () => undefined,
              )
            }
          >
            <Words content={c.content} />
          </Text>
        );
      case "note":
        return c.label;
      default:
        return (
          <Text key={i} style={styles[c.kind]}>
            <Words content={c.content} />
          </Text>
        );
    }
  });
}

const alignOf = (align: string | null | undefined): TextStyle["textAlign"] =>
  align === "center" ? "center" : align === "end" ? "right" : "left";

/** Columns as wide as their longest cell, up to a limit: past it, the cell takes more lines. */
function Table({ table }: { table: Extract<Block, { kind: "table" }> }) {
  const theme = useTheme();
  const t = useTranslations("answer");
  const rows = [table.head, ...table.rows];
  const widths = table.head.map((_, c) => {
    const longest = Math.max(...rows.map((row) => inlineText(row[c] ?? []).length));
    return Math.min(220, Math.max(64, longest * 8 + 22));
  });
  return (
    <ScrollView horizontal accessibilityLabel={t("table")}>
      <View style={[styles.table, { borderColor: theme.line }]}>
        {rows.map((row, r) => (
          <View
            key={r}
            style={[
              styles.row,
              { borderColor: theme.line },
              r === 0 && { borderTopWidth: 0, backgroundColor: theme.bg },
            ]}
          >
            {row.map((cell, c) => (
              <Text
                key={c}
                selectable
                style={[
                  styles.cell,
                  { width: widths[c], color: theme.text, textAlign: alignOf(table.align[c]) },
                  r === 0 && styles.strong,
                ]}
              >
                <Words content={cell} />
              </Text>
            ))}
          </View>
        ))}
      </View>
    </ScrollView>
  );
}

/** The colours of code are those of the web app (`globals.css`). */
function scopeColor(scope: string | undefined, theme: Theme): string {
  if (!scope) return theme.text;
  if (/^(comment|quote|meta)$/.test(scope)) return theme.muted;
  if (/^(keyword|built_in|selector-tag|name|section)$/.test(scope)) return theme.accent;
  if (/^(string|regexp|addition|symbol)$/.test(scope)) return theme.ok;
  if (/^(number|literal|type|attr|attribute|variable|title)$/.test(scope)) return theme.warn;
  return scope === "deletion" ? theme.danger : theme.text;
}

function Code({ text, lang, closed }: { text: string; lang: string; closed: boolean }) {
  const theme = useTheme();
  const t = useTranslations("answer");
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const back = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(back);
  }, [copied]);
  // Still being written: it would be coloured again at every word.
  const tokens = closed ? highlight(text, lang) : null;
  return (
    <View style={[styles.code, { borderColor: theme.line, backgroundColor: theme.bg }]}>
      <View style={[styles.codeHead, { borderColor: theme.line }]}>
        <Text style={[styles.codeLang, { color: theme.muted }]}>{lang || t("code")}</Text>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t("copyCode")}
          hitSlop={8}
          style={styles.copy}
          onPress={() => void Clipboard.setStringAsync(text).then(() => setCopied(true))}
        >
          <Text accessibilityLiveRegion="polite" style={{ color: theme.accent }}>
            {t(copied ? "copied" : "copyCode")}
          </Text>
        </Pressable>
      </View>
      <ScrollView horizontal contentContainerStyle={styles.codeBody}>
        <Text selectable style={[styles.codeText, { color: theme.text }]}>
          {tokens
            ? tokens.map((token, i) => (
                <Text key={i} style={{ color: scopeColor(token.scope, theme) }}>
                  {token.text}
                </Text>
              ))
            : text}
        </Text>
      </ScrollView>
    </View>
  );
}

const styles = StyleSheet.create({
  blocks: {},
  text: { fontSize: 16, lineHeight: 23 },
  small: { fontSize: 14, lineHeight: 20 },
  heading: { fontWeight: "600", lineHeight: 25, marginTop: 4 },
  strong: { fontWeight: "700" },
  em: { fontStyle: "italic" },
  strike: { textDecorationLine: "line-through" },
  inlineCode: { fontFamily: MONO, fontSize: 14 },
  inlineMath: { fontStyle: "italic" },
  math: { fontSize: 17, lineHeight: 26, fontStyle: "italic", paddingVertical: 4 },
  quote: { borderLeftWidth: 3, paddingLeft: 10, gap: 8 },
  rule: { height: StyleSheet.hairlineWidth, marginVertical: 4 },
  list: { gap: 6 },
  item: { flexDirection: "row", gap: 8 },
  mark: { minWidth: 16 },
  itemBody: { flex: 1, gap: 6 },
  table: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 10, overflow: "hidden" },
  row: { flexDirection: "row", borderTopWidth: StyleSheet.hairlineWidth },
  cell: { fontSize: 14, lineHeight: 20, paddingHorizontal: 10, paddingVertical: 7 },
  code: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 10, overflow: "hidden" },
  codeHead: {
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
    paddingHorizontal: 10,
    borderBottomWidth: StyleSheet.hairlineWidth,
  },
  codeLang: { fontSize: 12 },
  copy: { minHeight: 36, justifyContent: "center" },
  codeBody: { padding: 10 },
  codeText: { fontFamily: MONO, fontSize: 13, lineHeight: 19 },
});
