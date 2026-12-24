import { useMemo, useState } from "react";
import { Pressable, ScrollView, StyleSheet, View } from "react-native";
import { useFormatter, useLocale, useTranslations } from "use-intl";
import { utc } from "@bragnan/client/calendar";
import {
  arranged,
  isNumber,
  largestOf,
  nextSort,
  sumOf,
  toCsv,
  worthOf,
  type Sort,
} from "@bragnan/client/table";
import type { Cell, TableColumn, TableView } from "@bragnan/client/views";
import { shareText } from "@/native";
import { useTheme } from "../theme";
import { useAnswer, useWrite } from "./context";
import { Act, Frame, Line, Small } from "./parts";
import { Text, TextInput } from "@/ui/Text";

/** From this many rows, a search helps; past a page, the others are behind the pages. */
const SEARCH_FROM = 8;
const PAGE = 20;

/** Rows people sort, search and take away; the numbers may be formulas. */
export function Table({ title, columns, rows, total }: TableView) {
  const t = useTranslations("views");
  const theme = useTheme();
  const locale = useLocale();
  const say = useSay();
  const { scope } = useAnswer();
  const [search, setSearch] = useState("");
  const [sort, setSort] = useState<Sort | null>(null);
  const [page, setPage] = useState(0);
  const worth = useMemo(() => worthOf({ columns, rows }, scope), [columns, rows, scope]);
  const shown = useMemo(() => arranged(worth, search, sort, locale), [worth, search, sort, locale]);
  const largest = largestOf(worth, columns);
  const pages = Math.ceil(shown.length / PAGE);
  const at = Math.min(page, Math.max(0, pages - 1));
  // Columns as wide as their longest cell, up to a limit: past it, the cell takes more lines.
  const widths = columns.map((column, c) => {
    const longest = Math.max(column.label.length + 2, ...worth.map((row) => say(row[c], column).length));
    return Math.min(210, Math.max(60, longest * 7.6 + 22));
  });
  const side = (c: TableColumn) => ({ textAlign: isNumber(c) ? ("right" as const) : ("left" as const) });
  const whole: Cell[] | null =
    total && shown.length > 0
      ? columns.map((c, i) => (isNumber(c) ? sumOf(shown, i) : i === 0 ? t("total") : ""))
      : null;

  return (
    <Frame
      bare
      title={title}
      actions={
        <Act
          label={t("export")}
          onPress={() =>
            void shareText(
              `${title || t("table")}.csv`,
              toCsv([columns.map((c) => c.label), ...shown]),
              "text/csv",
            )
          }
        />
      }
    >
      {rows.length >= SEARCH_FROM && (
        <TextInput
          value={search}
          onChangeText={(text) => {
            setSearch(text);
            setPage(0);
          }}
          placeholder={t("search")}
          accessibilityLabel={t("search")}
          placeholderTextColor={theme.muted}
          style={[styles.search, { color: theme.text, borderColor: theme.line }]}
        />
      )}
      <ScrollView horizontal accessibilityLabel={title ?? t("table")}>
        <View style={[styles.table, { borderColor: theme.line }]}>
          <View style={[styles.row, { backgroundColor: theme.bg }]}>
            {columns.map((column, c) => (
              <Pressable
                key={c}
                accessibilityRole="button"
                accessibilityState={{ selected: sort?.by === c }}
                onPress={() => {
                  setSort(nextSort(sort, c));
                  setPage(0);
                }}
                style={[styles.cell, { width: widths[c] }]}
              >
                <Text style={[styles.head, side(column), { color: theme.text }]}>
                  {column.label}
                  {sort?.by === c ? (sort.down ? " ↓" : " ↑") : ""}
                </Text>
              </Pressable>
            ))}
          </View>
          {shown.slice(at * PAGE, (at + 1) * PAGE).map((row, r) => (
            <View key={r} style={[styles.row, styles.line, { borderColor: theme.line }]}>
              {columns.map((column, c) => (
                <View key={c} style={[styles.cell, { width: widths[c] }]}>
                  {column.type === "bar" && typeof row[c] === "number" && (
                    <View
                      style={[
                        styles.bar,
                        {
                          backgroundColor: theme.chart[0],
                          width: `${largest[c] ? (Math.abs(row[c]) / largest[c]) * 100 : 0}%`,
                        },
                      ]}
                    />
                  )}
                  <Line
                    style={[
                      styles.text,
                      side(column),
                      column.type === "badge" && { color: theme.accent, fontWeight: "600" },
                    ]}
                  >
                    {say(row[c], column)}
                  </Line>
                </View>
              ))}
            </View>
          ))}
          {shown.length === 0 && (
            <View style={styles.cell}>
              <Small>{t("nothing")}</Small>
            </View>
          )}
          {whole && (
            <View style={[styles.row, styles.line, { borderColor: theme.line, backgroundColor: theme.bg }]}>
              {columns.map((column, c) => (
                <View key={c} style={[styles.cell, { width: widths[c] }]}>
                  <Text style={[styles.head, side(column), { color: theme.text }]}>
                    {say(whole[c], column)}
                  </Text>
                </View>
              ))}
            </View>
          )}
        </View>
      </ScrollView>
      {pages > 1 && (
        <View style={styles.pages}>
          <Small>{`${t("rows", { count: shown.length })} · ${at + 1}/${pages}`}</Small>
          <View style={styles.pages}>
            {at > 0 && <Act label={t("previous")} onPress={() => setPage(at - 1)} />}
            {at < pages - 1 && <Act label={t("next")} onPress={() => setPage(at + 1)} />}
          </View>
        </View>
      )}
    </Frame>
  );
}

/** A cell in words: its number with its unit, its date as people say it. */
function useSay() {
  const t = useTranslations("views");
  const write = useWrite();
  const format = useFormatter();
  return (cell: Cell | undefined, column: TableColumn): string => {
    if (cell === null || cell === undefined) return "–";
    if (typeof cell === "boolean") return cell ? `✓ ${t("yes")}` : `✗ ${t("no")}`;
    if (typeof cell === "number") return write(cell, column);
    if (column.type === "date" && /^\d{4}-\d{2}-\d{2}$/.test(cell))
      return format.dateTime(utc(cell), { dateStyle: "medium", timeZone: "UTC" });
    return cell;
  };
}

const styles = StyleSheet.create({
  search: { minHeight: 40, borderWidth: 1, borderRadius: 10, paddingHorizontal: 10, fontSize: 15 },
  table: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 10, overflow: "hidden" },
  row: { flexDirection: "row" },
  line: { borderTopWidth: StyleSheet.hairlineWidth },
  cell: { paddingHorizontal: 10, paddingVertical: 8, justifyContent: "center" },
  head: { fontSize: 13, fontWeight: "600", lineHeight: 18 },
  text: { fontSize: 14, lineHeight: 20 },
  bar: { position: "absolute", left: 0, top: 4, bottom: 4, borderRadius: 4, opacity: 0.25 },
  pages: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 14 },
});
