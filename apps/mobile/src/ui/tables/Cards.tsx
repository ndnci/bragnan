/** A table shown as columns of cards, as on the web: they slide sideways, and a card is moved with the button it has. */
import { useState } from "react";
import { Pressable, ScrollView, StyleSheet, View } from "react-native";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { lanesOf, NO_LANE, saidOn, valueOfLane } from "@bragnan/client/tableLanes";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "../failure";
import { IconButton, Note, Notice } from "../kit";
import { PickList } from "../Pick";
import { Sheet } from "../Sheet";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { inkOf, titleField, useWords, type Cell, type Field, type Labels, type Row } from "./cells";

export function Cards({
  table,
  lane,
  fields,
  rows,
  labels,
  total,
  onOpen,
}: {
  table: Schemas["DataTableDetail"];
  /** The choice, or the box, whose values are the columns. */
  lane: Field;
  /** The columns of the table that are shown: a card has the first ones that say something. */
  fields: readonly Field[];
  rows: Row[];
  labels: Labels;
  total: number;
  onOpen: () => void;
}) {
  const t = useTranslations("shared.tables");
  const tc = useTranslations("common");
  const theme = useTheme();
  const words = useWords();
  const format = useFormatter();
  const failure = useFailure();
  const api = useApi();
  const qc = useQueryClient();
  const { instance } = useApp();
  const [moving, setMoving] = useState<Row | null>(null);
  const title = titleField(table.fields);
  const nameOf = (r: Row) => (title && words(title, r.cells[title.key], labels)) || t("untitled");
  const edits = table.can_edit && !table.archived_at;
  const move = useMutation({
    mutationFn: ({ row, value }: { row: string; value: Cell }) =>
      unwrap(
        api.POST("/api/v1/tables/{id}/rows", {
          params: { path: { id: table.id } },
          body: { rows: [{ id: row, cells: { [lane.key]: value } }] as Schemas["TableRowRequest"][] },
        }),
      ),
    // The card is in its column at once; what was refused goes back to what the server has.
    onMutate: ({ row, value }) =>
      qc.setQueriesData<{ rows: Row[] }>(
        { queryKey: ["tables", instance?.id, table.id, "rows"] },
        (page) =>
          page && {
            ...page,
            rows: page.rows.map((r) =>
              r.id === row ? { ...r, cells: { ...r.cells, [lane.key]: value } } : r,
            ),
          },
      ),
    // The data of a page may be counted in it.
    onSettled: () => Promise.all(["tables", "values"].map((of) => qc.invalidateQueries({ queryKey: [of] }))),
  });
  const lanes = lanesOf(lane, rows, { without: t("without"), yes: t("yes"), no: t("no") });
  return (
    <View style={styles.all}>
      {move.isError && <Notice tone="danger">{failure(move.error)}</Notice>}
      <ScrollView horizontal showsHorizontalScrollIndicator={false} contentContainerStyle={styles.lanes}>
        {lanes.map((l) => (
          <View key={l.id} style={[styles.lane, { backgroundColor: theme.bg }]}>
            <View style={styles.head}>
              <View
                style={[
                  styles.dot,
                  { backgroundColor: l.color === "yes" ? theme.ok : inkOf(l.color, theme) },
                ]}
              />
              <Text
                accessibilityRole="header"
                numberOfLines={1}
                style={[styles.title, { color: theme.text }]}
              >
                {l.name}
              </Text>
              <Note>{format.number(l.rows.length)}</Note>
            </View>
            {l.rows.map((r) => (
              <View
                key={r.id}
                style={[styles.card, { backgroundColor: theme.surface, borderColor: theme.line }]}
              >
                <Pressable accessibilityRole="button" onPress={onOpen} style={styles.said}>
                  <Text style={[styles.name, { color: theme.text }]}>{nameOf(r)}</Text>
                  {saidOn(fields, r, [title?.key, lane.key]).map((f) => (
                    <Text key={f.id} numberOfLines={1} style={[styles.more, { color: theme.muted }]}>
                      {words(f, r.cells[f.key], labels)}
                    </Text>
                  ))}
                </Pressable>
                {edits && (
                  <IconButton
                    icon="transfer"
                    label={t("moveOne", { name: nameOf(r) })}
                    onPress={() => setMoving(r)}
                  />
                )}
              </View>
            ))}
            {l.rows.length === 0 && <Note>{t("looks.noCard")}</Note>}
          </View>
        ))}
      </ScrollView>
      {total > rows.length && <Note>{t("looks.someOnly", { count: rows.length, total })}</Note>}
      <Sheet
        open={!!moving}
        title={moving ? t("moveOne", { name: nameOf(moving) }) : ""}
        close={tc("cancel")}
        onClose={() => setMoving(null)}
      >
        {moving && (
          <PickList
            options={lanes
              // A choice every row must have is never taken off.
              .filter((l) => l.id !== NO_LANE || !lane.required)
              .map((l) => ({ value: l.id, label: l.name }))}
            chosen={lanes.filter((l) => l.rows.some((r) => r.id === moving.id)).map((l) => l.id)}
            onPick={(to) => {
              move.mutate({ row: moving.id, value: valueOfLane(lane, to) });
              setMoving(null);
            }}
          />
        )}
      </Sheet>
    </View>
  );
}

const styles = StyleSheet.create({
  all: { gap: 8 },
  lanes: { gap: 10, alignItems: "flex-start" },
  lane: { width: 236, borderRadius: 14, padding: 10, gap: 8 },
  head: { flexDirection: "row", alignItems: "center", gap: 8 },
  dot: { width: 9, height: 9, borderRadius: 5 },
  title: { flex: 1, fontSize: 14, lineHeight: 20, fontWeight: "600" },
  card: {
    flexDirection: "row",
    alignItems: "flex-start",
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: 12,
    paddingStart: 12,
    paddingEnd: 4,
    paddingVertical: 8,
  },
  said: { flex: 1, gap: 3, paddingVertical: 4 },
  name: { fontSize: 14, lineHeight: 20, fontWeight: "600" },
  more: { fontSize: 13, lineHeight: 18 },
});
