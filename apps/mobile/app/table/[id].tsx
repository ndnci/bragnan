/** The rows of a table, one card each: found by words or by their state, added, changed. */
import { useEffect, useState } from "react";
import { Pressable, RefreshControl, ScrollView, StyleSheet, View } from "react-native";
import { Stack, useLocalSearchParams } from "expo-router";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { ofTable } from "@bragnan/client/copies";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useCopies } from "@/copies";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { Button, Field as TextField, Note, Notice, Screen } from "@/ui/kit";
import { Pick } from "@/ui/Pick";
import { SkeletonRows } from "@/ui/Skeleton";
import { inkOf, isEmpty, titleField, useWords, type Field, type Labels, type Row } from "@/ui/tables/cells";
import { CopyState } from "@/ui/tables/CopyState";
import { RowForm } from "@/ui/tables/RowForm";
import { mix, useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

/** Rows added to the screen at a time; the server gives `MOST` at once. */
const STEP = 50;
const MOST = 500;
/** Columns a card shows besides its name: all of them are in the row. */
const ON_CARD = 5;

export default function Table() {
  const { id } = useLocalSearchParams<{ id: string }>();
  const t = useTranslations("shared.tables");
  const theme = useTheme();
  const failure = useFailure();
  const api = useApi();
  const { instance } = useApp();
  const [typed, setTyped] = useState("");
  const [search, setSearch] = useState("");
  const [state, setState] = useState("");
  const [limit, setLimit] = useState(STEP);
  const [open, setOpen] = useState<Row | "new" | null>(null);
  useEffect(() => {
    const wait = setTimeout(() => setSearch(typed.trim()), 300);
    return () => clearTimeout(wait);
  }, [typed]);
  const table = useQuery({
    queryKey: ["tables", instance?.id, id],
    queryFn: () => unwrap(api.GET("/api/v1/tables/{id}", { params: { path: { id } } })),
  });
  // The first column with choices says where a row stands.
  const stage = table.data?.fields.find((f) => f.kind === "choice" && (f.options.choices ?? []).length > 0);
  const body = {
    // The document of the API says of a value that it is any JSON, which its types cannot.
    conditions: stage && state ? [{ field: stage.key, op: "is" as const, value: state as never }] : [],
    search: search || null,
    sort: [],
    limit,
    offset: 0,
  };
  const rows = useQuery({
    queryKey: ["tables", instance?.id, id, "rows", body],
    placeholderData: keepPreviousData,
    queryFn: () => unwrap(api.POST("/api/v1/tables/{id}/rows/find", { params: { path: { id } }, body })),
  });
  const copy = ofTable(useCopies().data, id);
  const labels: Labels = rows.data?.labels ?? {};
  const title = <Stack.Screen options={{ title: table.data?.name ?? "" }} />;

  if (!table.data)
    return (
      <Screen>
        {title}
        {table.isError ? <Notice tone="danger">{failure(table.error)}</Notice> : <SkeletonRows />}
      </Screen>
    );
  if (open)
    return (
      <>
        {title}
        <RowForm
          table={table.data}
          row={open === "new" ? undefined : open}
          labels={labels}
          onClose={() => setOpen(null)}
        />
      </>
    );
  const found = (rows.data?.rows ?? []) as Row[];
  const total = rows.data?.total ?? 0;
  const narrowed = !!search || !!state;
  return (
    <ScrollView
      style={{ backgroundColor: theme.bg }}
      contentContainerStyle={styles.body}
      keyboardShouldPersistTaps="handled"
      refreshControl={
        <RefreshControl
          refreshing={rows.isRefetching}
          onRefresh={() => void Promise.all([table.refetch(), rows.refetch()])}
        />
      }
    >
      {title}
      {copy && <CopyState of={copy} />}
      <TextField label={t("search")} value={typed} onChangeText={setTyped} returnKeyType="search" />
      {stage && (
        <>
          <Note>{stage.name}</Note>
          <Pick
            label={stage.name}
            options={[
              { value: "", label: t("all") },
              ...(stage.options.choices ?? []).map((c) => ({ value: c.id ?? "", label: c.name })),
            ]}
            chosen={[state]}
            onChange={([one]) => setState(one ?? "")}
          />
        </>
      )}
      {table.data.can_edit && !table.data.archived_at && (
        <Button label={t("addRow")} onPress={() => setOpen("new")} />
      )}
      {rows.isError && <Notice tone="danger">{failure(rows.error)}</Notice>}
      {rows.isPending && <SkeletonRows />}
      {rows.data && (
        <Note>{total === 0 ? t(narrowed ? "noRow" : "noRowYet") : t("rows", { count: total })}</Note>
      )}
      {found.map((r) => (
        <RowCard key={r.id} table={table.data} row={r} labels={labels} onOpen={() => setOpen(r)} />
      ))}
      {found.length < total && limit < MOST && (
        <Button
          kind="plain"
          label={t("more")}
          busy={rows.isFetching}
          onPress={() => setLimit(Math.min(MOST, limit + STEP))}
        />
      )}
    </ScrollView>
  );
}

function RowCard({
  table,
  row,
  labels,
  onOpen,
}: {
  table: Schemas["DataTableDetail"];
  row: Row;
  labels: Labels;
  onOpen: () => void;
}) {
  const t = useTranslations("shared.tables");
  const theme = useTheme();
  const words = useWords();
  const title = titleField(table.fields);
  const name = (title && words(title, row.cells[title.key], labels)) || t("untitled");
  const said = table.fields
    .filter((f) => f.id !== title?.id && f.kind !== "long_text" && !isEmpty(row.cells[f.key]))
    .slice(0, ON_CARD);
  const aloud = said.map((f) => `${f.name}: ${words(f, row.cells[f.key], labels)}`);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={[name, ...aloud].join(", ")}
      onPress={onOpen}
      style={({ pressed }) => [
        styles.card,
        { backgroundColor: theme.surface, borderColor: theme.line, opacity: pressed ? 0.8 : 1 },
      ]}
    >
      <Text style={[styles.name, { color: theme.text }]} numberOfLines={2}>
        {name}
      </Text>
      {said.map((f) => (
        <View key={f.id} style={styles.line}>
          <Text style={[styles.column, { color: theme.muted }]} numberOfLines={1}>
            {f.name}
          </Text>
          {f.kind === "choice" || f.kind === "tags" ? (
            <Choices field={f} value={row.cells[f.key]} />
          ) : (
            <Text style={[styles.value, { color: theme.text }]} numberOfLines={2}>
              {words(f, row.cells[f.key], labels)}
            </Text>
          )}
        </View>
      ))}
    </Pressable>
  );
}

function Choices({ field, value }: { field: Field; value: Row["cells"][string] }) {
  const theme = useTheme();
  const ids = Array.isArray(value) ? value : [value];
  return (
    <View style={styles.choices}>
      {(field.options.choices ?? [])
        .filter((c) => ids.includes(c.id))
        .map((c) => {
          const ink = inkOf(c.color, theme);
          return (
            <Text
              key={c.id}
              style={[styles.choice, { color: ink, backgroundColor: mix(ink, theme.surface, 0.14) }]}
            >
              {c.name}
            </Text>
          );
        })}
    </View>
  );
}

const styles = StyleSheet.create({
  body: { padding: 16, gap: 10 },
  card: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 14, padding: 14, gap: 6 },
  name: { fontSize: 16, lineHeight: 22, fontWeight: "600" },
  line: { flexDirection: "row", alignItems: "flex-start", gap: 10 },
  column: { width: "36%", fontSize: 13, lineHeight: 20 },
  value: { flex: 1, fontSize: 14, lineHeight: 20 },
  choices: { flex: 1, flexDirection: "row", flexWrap: "wrap", gap: 6 },
  choice: { fontSize: 13, lineHeight: 20, borderRadius: 10, paddingHorizontal: 8, overflow: "hidden" },
});
