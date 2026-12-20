/**
 * An answer drawn with native views. It is read by the same reader as on the web
 * (`@bragnan/client`), so both say the same thing; only how it looks is decided here.
 */
import { useEffect, useState } from "react";
import {
  Image,
  Linking,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Text,
  View,
  type TextStyle,
} from "react-native";
import * as Clipboard from "expo-clipboard";
import { useTranslations } from "use-intl";
import { inlineText, parseMarkdown, readableMath, type Block, type Inline } from "@bragnan/client";
import { highlight } from "@bragnan/client/highlight";
import { useApp } from "@/state";
import { useTheme, type Theme } from "./theme";

const MONO = Platform.select({ ios: "Menlo", default: "monospace" });

export function Markdown({ source }: { source: string }) {
  return (
    <View style={styles.blocks}>
      <Blocks blocks={parseMarkdown(source)} />
    </View>
  );
}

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
      return <Paragraph content={block.content} />;
    case "quote":
      return (
        <View style={[styles.quote, { borderColor: theme.accent }]}>
          <Blocks blocks={block.blocks} />
        </View>
      );
    case "code":
      return <Code text={block.text} lang={block.lang} closed={block.closed} />;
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
    case "table":
      return <Table table={block} />;
  }
}

/** Words, and the pictures among them: a picture cannot be inside a text, it goes under it. */
function Paragraph({ content }: { content: Inline[] }) {
  const theme = useTheme();
  const pictures = content.filter((c) => c.kind === "image");
  const words = content.filter((c) => c.kind !== "image");
  return (
    <>
      {words.some((c) => c.kind !== "break") && (
        <Text selectable style={[styles.text, { color: theme.text }]}>
          <Words content={words} />
        </Text>
      )}
      {pictures.map((p, i) => (
        <FilePicture key={i} id={p.file} alt={p.alt} />
      ))}
    </>
  );
}

function Words({ content }: { content: Inline[] }) {
  const theme = useTheme();
  return content.map((c, i) => {
    switch (c.kind) {
      case "text":
        return c.text;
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
        return (
          <Text
            key={i}
            accessibilityRole="link"
            style={{ color: theme.accent, textDecorationLine: "underline" }}
            onPress={() => void Linking.openURL(c.href).catch(() => undefined)}
          >
            <Words content={c.content} />
          </Text>
        );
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

/** A picture of Files: asked with this phone's access, which stays out of its address. */
function FilePicture({ id, alt }: { id: string; alt: string }) {
  const theme = useTheme();
  const { session } = useApp();
  const [access, setAccess] = useState<string | null>(null);
  const [ratio, setRatio] = useState(1.5);
  const [gone, setGone] = useState(false);
  useEffect(() => {
    let here = true;
    void session?.accessToken().then(
      (token) => here && setAccess(token),
      () => here && setGone(true),
    );
    return () => {
      here = false;
    };
  }, [session]);
  if (gone) return <Text style={[styles.text, { color: theme.muted }]}>{alt}</Text>;
  if (!session || !access) return null;
  return (
    <Image
      accessibilityLabel={alt}
      alt={alt}
      source={{
        uri: `${session.instance.url}/api/v1/files/${id}/content`,
        headers: { authorization: `Bearer ${access}` },
      }}
      resizeMode="contain"
      style={[styles.picture, { aspectRatio: ratio }]}
      onLoad={({ nativeEvent: { source } }) => {
        if (source.width > 0 && source.height > 0) setRatio(source.width / source.height);
      }}
      onError={() => setGone(true)}
    />
  );
}

const styles = StyleSheet.create({
  blocks: { gap: 10 },
  text: { fontSize: 16, lineHeight: 23 },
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
  picture: { width: "100%", maxHeight: 420, borderRadius: 10 },
});
