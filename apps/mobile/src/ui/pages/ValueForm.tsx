/** New data for pages, or one that is there (ADR-0285): what it is, where it comes from, and which pages have it. */
import { useMemo, useState } from "react";
import { StyleSheet, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { useLocale, useTranslations } from "use-intl";
import { fold } from "@bragnan/client/table";
import {
  MEASURES,
  MOST_CHOICES,
  UNITS,
  VALUE_KINDS,
  waysOf,
  type ValueKind,
  type ValueShape,
  type ValueWay,
} from "@bragnan/client/values";
import currencies from "@bragnan/reference/currencies.json";
import { unwrap } from "@bragnan/sdk";
import { isOwn, usePages } from "@/pages";
import { useApi, useApp } from "@/state";
import { useMyValues, useSaveValue, type PageValue, type PageValueRequest } from "@/values";
import type { IconName } from "../icons";
import { Actions, Button, Field, Label, Note, Screen } from "../kit";
import { Pick, PickFound, type PickOption } from "../Pick";
import { Segments } from "../Segments";
import { ApiFields, type ApiSource } from "./ApiFields";
import { Refused } from "./data";
import { useTables } from "./looks";
import { numberIn, Switched, ValueInput } from "./ValueInput";

const ICONS: Record<ValueKind, IconName> = {
  number: "calculate",
  text: "text",
  date: "calendar",
  choice: "details",
  switch: "check",
  place: "place",
  places: "web",
};
export const kindIcon = (kind: string): IconName => ICONS[kind as ValueKind] ?? "text";

interface TableSource {
  table_id?: string;
  view_id?: string | null;
  field?: string | null;
  measure?: (typeof MEASURES)[number] | null;
}
const sourceOf = (value?: PageValue) =>
  (value?.source ?? null) as ({ from: ValueWay; formula?: string } & TableSource & ApiSource) | null;

export function ValueForm({
  value,
  page,
  wanted,
  onClose,
  onMade,
}: {
  value?: PageValue;
  /** The page it is made from. */
  page: string;
  /** What the widget that asks for it needs. */
  wanted?: ValueKind;
  onClose: () => void;
  /** Once it is there: by its name, for what asked for it. */
  onMade?: (value: PageValue) => void;
}) {
  const t = useTranslations("shared.pages.data");
  const tp = useTranslations("shared.pages");
  const save = useSaveValue();
  const given = sourceOf(value);
  const [label, setLabel] = useState(value?.label ?? "");
  const [kind, setKind] = useState<ValueKind>((value?.kind as ValueKind) ?? wanted ?? "number");
  const [chosenFrom, setFrom] = useState<ValueWay>(given?.from ?? "typed");
  const [formula, setFormula] = useState(given?.formula ?? "");
  const [table, setTable] = useState<TableSource>(given?.from === "table" ? given : {});
  const [inApi, setInApi] = useState<ApiSource>(given?.from === "api" ? given : {});
  const [unit, setUnit] = useState(value?.shape.unit ?? "");
  const said = (n?: number | null) => (n === null || n === undefined ? "" : String(n));
  const [limits, setLimits] = useState({
    min: said(value?.shape.min),
    max: said(value?.shape.max),
    step: said(value?.shape.step),
  });
  const [choices, setChoices] = useState((value?.shape.choices ?? []).join("\n"));
  const [worth, setWorth] = useState<unknown>(given ? null : (value?.value ?? null));
  const [everywhere, setEverywhere] = useState(value?.everywhere ?? true);
  const [pages, setPages] = useState<string[]>(value ? value.pages : [page]);
  const own = (usePages().data ?? []).filter(isOwn);

  const ways = waysOf(kind);
  const from = ways.includes(chosenFrom) ? chosenFrom : "typed";
  const listed = useMemo(
    () => [
      ...new Set(
        choices
          .split("\n")
          .map((c) => c.trim())
          .filter(Boolean),
      ),
    ],
    [choices],
  );
  const shape: ValueShape =
    kind === "number"
      ? {
          unit: unit || undefined,
          min: numberIn(limits.min),
          max: numberIn(limits.max),
          step: numberIn(limits.step),
        }
      : kind === "choice"
        ? { choices: listed }
        : {};
  const lacks =
    !label.trim() ||
    (kind === "choice" && (listed.length === 0 || listed.length > MOST_CHOICES)) ||
    (from === "formula" && !formula.trim()) ||
    (from === "table" && !table.table_id) ||
    (from === "api" && (!inApi.connection_id || !inApi.path?.trim() || inApi.pointer === undefined));
  return (
    <Screen>
      <Field label={t("label")} value={label} maxLength={80} onChangeText={setLabel} />
      <Note>{value ? t("nameStays", { name: `{{${value.name}}}` }) : t("labelAbout")}</Note>
      {!value && !wanted && (
        <View style={styles.field}>
          <Label>{t("kind")}</Label>
          <Pick
            label={t("kind")}
            options={VALUE_KINDS.map((k) => ({
              value: k,
              label: t(`kinds.${k}.name`),
              note: t(`kinds.${k}.about`),
            }))}
            chosen={[kind]}
            onChange={([k]) => {
              setKind(k as ValueKind);
              setWorth(k === "switch" ? false : null);
            }}
          />
        </View>
      )}
      {ways.length > 1 && (
        <View style={styles.field}>
          <Label>{t("from")}</Label>
          <Segments
            label={t("from")}
            value={from}
            options={ways.map((w) => ({ value: w, label: t(`ways.${w}`) }))}
            onChange={setFrom}
          />
          <Note>{t(`waysAbout.${from}`)}</Note>
        </View>
      )}
      {from === "formula" && <FormulaField formula={formula} except={value?.name} onChange={setFormula} />}
      {from === "table" && <TableFields table={table} onChange={setTable} />}
      {from === "api" && <ApiFields source={inApi} kind={kind} choices={listed} onChange={setInApi} />}
      {kind === "choice" && (
        <View style={styles.field}>
          <Field label={t("choices")} multiline value={choices} onChangeText={setChoices} />
          <Note>{t("choicesAbout")}</Note>
        </View>
      )}
      {kind === "number" && <UnitField unit={unit} onChange={setUnit} />}
      {kind === "number" && from === "typed" && (
        <View style={styles.field}>
          <View style={styles.limits}>
            {(["min", "max", "step"] as const).map((k) => (
              <View key={k} style={styles.limit}>
                <Field
                  label={t(k)}
                  keyboardType="numeric"
                  value={limits[k]}
                  onChangeText={(text) => setLimits({ ...limits, [k]: text })}
                />
              </View>
            ))}
          </View>
          <Note>{t("limitsAbout")}</Note>
        </View>
      )}
      {from === "typed" && (
        <ValueInput value={{ name: "", kind, value: worth, shape }} label={t("worth")} onChange={setWorth} />
      )}
      <View style={styles.field}>
        <Switched label={t("everywhere")} on={everywhere} onChange={setEverywhere} />
        <Note>{t("everywhereAbout")}</Note>
      </View>
      {!everywhere && (
        <View style={styles.field}>
          <Label>{t("pages")}</Label>
          <Pick
            many
            label={t("pages")}
            options={own.map((p) => ({ value: p.id, label: p.name }))}
            chosen={pages}
            onChange={setPages}
          />
        </View>
      )}
      <Refused error={save.error} />
      <Actions>
        <Button kind="neutral" label={tp("cancel")} onPress={onClose} />
        <Button
          label={value ? tp("save") : t("make")}
          disabled={lacks}
          busy={save.isPending}
          onPress={() =>
            save.mutate(
              {
                ...(value ? { id: value.id } : { kind }),
                label: label.trim(),
                shape: shape as PageValueRequest["shape"],
                source: (from === "typed"
                  ? null
                  : from === "formula"
                    ? { from, formula }
                    : from === "api"
                      ? { every: 60, ...inApi, from }
                      : { ...table, from }) as PageValueRequest["source"],
                everywhere,
                ...(!everywhere && { pages }),
                ...(from === "typed" && { value: worth as PageValueRequest["value"] }),
              },
              {
                onSuccess: (now) => {
                  onMade?.(now);
                  onClose();
                },
              },
            )
          }
        />
      </Actions>
    </Screen>
  );
}

function FormulaField({
  formula,
  except,
  onChange,
}: {
  formula: string;
  /** The one that is being written: it cannot need itself. */
  except?: string;
  onChange: (formula: string) => void;
}) {
  const t = useTranslations("shared.pages.data");
  const known = (useMyValues().data ?? []).filter(
    (v) => v.name !== except && ["number", "date", "switch", "places"].includes(v.kind),
  );
  return (
    <View style={styles.field}>
      <Field
        label={t("formula")}
        value={formula}
        maxLength={500}
        autoCapitalize="none"
        autoCorrect={false}
        onChangeText={onChange}
      />
      <Note>{t("formulaAbout")}</Note>
      <PutIn
        values={known}
        onPut={(v) => onChange(`${formula}${formula && !formula.endsWith(" ") ? " " : ""}${v.name}`)}
      />
    </View>
  );
}

/** The data there is, each put in a text or a formula by one press. */
export function PutIn({
  values,
  onPut,
}: {
  values: readonly { name: string; label: string }[];
  onPut: (value: { name: string }) => void;
}) {
  const t = useTranslations("shared.pages.data");
  if (values.length === 0) return null;
  return (
    <View style={styles.put}>
      <Note>{t("putIn")}</Note>
      {values.map((v) => (
        <Button key={v.name} small kind="light" label={v.label} onPress={() => onPut(v)} />
      ))}
    </View>
  );
}

const COUNT = "count";

/** The columns of a table and its views. */
export function useTable(id: string | undefined) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["tables", instance?.id, id],
    enabled: !!id,
    queryFn: () => unwrap(api.GET("/api/v1/tables/{id}", { params: { path: { id: id! } } })),
  }).data;
}

function TableFields({ table, onChange }: { table: TableSource; onChange: (table: TableSource) => void }) {
  const t = useTranslations("shared.pages.data");
  const tt = useTranslations("shared.pages.tile");
  const tm = useTranslations("shared.pages.measures.measureOf");
  const tables = useTables();
  const detail = useTable(table.table_id);
  const views = detail?.views ?? [];
  const numbers = (detail?.fields ?? []).filter((f) => ["number", "money", "formula"].includes(f.kind));
  return (
    <>
      <View style={styles.field}>
        <Label>{tt("table")}</Label>
        <Pick
          label={tt("table")}
          options={(tables.data ?? []).map((x) => ({
            value: x.id,
            label: x.name,
            note: x.description ?? undefined,
          }))}
          chosen={table.table_id ? [table.table_id] : []}
          onChange={([table_id]) => onChange(table_id ? { table_id } : {})}
        />
        {tables.data?.length === 0 && <Note>{tt("noTable")}</Note>}
      </View>
      {views.length > 0 && (
        <View style={styles.field}>
          <Label>{tt("view")}</Label>
          <Pick
            label={tt("view")}
            options={[
              { value: "", label: tt("viewAll") },
              ...views.map((v) => ({ value: v.id, label: v.name })),
            ]}
            chosen={[table.view_id ?? ""]}
            onChange={([view_id]) => onChange({ ...table, view_id: view_id || null })}
          />
          <Note>{t("viewAbout")}</Note>
        </View>
      )}
      {detail && (
        <View style={styles.field}>
          <Label>{t("counted")}</Label>
          <Pick
            label={t("counted")}
            options={[
              { value: COUNT, label: t("rows") },
              ...numbers.flatMap((f) =>
                MEASURES.map((m) => ({ value: `${m}:${f.key}`, label: tm(m, { field: f.name }) })),
              ),
            ]}
            chosen={[table.field ? `${table.measure ?? "sum"}:${table.field}` : COUNT]}
            onChange={([chosen]) => {
              const measure = MEASURES.find((m) => chosen?.startsWith(`${m}:`));
              onChange({
                table_id: table.table_id,
                view_id: table.view_id,
                ...(measure && { measure, field: chosen!.slice(measure.length + 1) }),
              });
            }}
          />
        </View>
      )}
    </>
  );
}

/** What a number counts: a unit, a currency, or a word of the person. */
function UnitField({ unit, onChange }: { unit: string; onChange: (unit: string) => void }) {
  const t = useTranslations("shared.pages.data");
  const locale = useLocale();
  const [search, setSearch] = useState("");
  const all = useMemo((): PickOption[] => {
    // Some phones do not have the names of the currencies: their codes say enough.
    let nameOf = (code: string) => code;
    try {
      const names = new Intl.DisplayNames([locale], { type: "currency" });
      nameOf = (code) => names.of(code) ?? code;
    } catch {
      // Their codes, then.
    }
    return [
      ...UNITS.map((u) => ({ value: u as string, label: u as string })),
      ...currencies.map((code) => {
        const name = nameOf(code);
        return { value: code, label: name, note: name === code ? undefined : code };
      }),
    ];
  }, [locale]);
  const words = fold(search);
  const found = all.filter((o) => fold(`${o.label} ${o.value}`).includes(words));
  const typed = search.slice(0, 20);
  return (
    <View style={styles.field}>
      <Label>{t("unit")}</Label>
      <PickFound
        label={t("unit")}
        value={all.find((o) => o.value === unit)?.label ?? unit}
        nothing=""
        options={[
          ...(typed
            ? found.some((o) => o.value === typed)
              ? []
              : [{ value: typed, label: typed }]
            : [{ value: "", label: t("unitNone") }]),
          ...found,
        ]}
        onSearch={setSearch}
        onPick={onChange}
      />
      <Note>{t("unitAbout")}</Note>
    </View>
  );
}

const styles = StyleSheet.create({
  field: { gap: 6 },
  limits: { flexDirection: "row", gap: 8 },
  limit: { flex: 1 },
  put: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 6 },
});
