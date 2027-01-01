/** What a widget follows of the data of its page, chosen (ADR-0285): the same fields as on the web. */
import { useState, type ReactNode } from "react";
import { Modal, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { COLUMNS_FOR, type FollowedColumn, type ValueKind } from "@bragnan/client/values";
import { isOwn, type Page } from "@/pages";
import type { PageValue } from "@/values";
import { Actions, Button, IconButton, Label, Note } from "../kit";
import { Pick, type PickOption } from "../Pick";
import { Segments } from "../Segments";
import { usePageData, useWriteValue } from "./data";
import { useTable, ValueForm } from "./ValueForm";

/** The data of the page as options of a list, with what each is worth now. */
export function useOptions(kinds?: readonly string[]): PickOption[] {
  const { values } = usePageData();
  const write = useWriteValue();
  return values
    .filter((v) => !kinds || kinds.includes(v.kind))
    .map((v) => ({ value: v.name, label: v.label, note: write(v) ?? undefined }));
}

/** Makes what the list lacks, over the form of the widget. */
function NewData({
  page,
  kind,
  onMade,
}: {
  page: Page;
  kind?: ValueKind;
  onMade: (value: PageValue) => void;
}) {
  const t = useTranslations("shared.pages.data");
  const [making, setMaking] = useState(false);
  if (!isOwn(page)) return null;
  return (
    <>
      <Actions>
        <Button small kind="light" icon="plus" label={t("new")} onPress={() => setMaking(true)} />
      </Actions>
      <Modal visible={making} animationType="slide" onRequestClose={() => setMaking(false)}>
        <ValueForm page={page.id} wanted={kind} onClose={() => setMaking(false)} onMade={onMade} />
      </Modal>
    </>
  );
}

/** What a widget of data shows. */
export function NamesField({
  page,
  names,
  onChange,
}: {
  page: Page;
  names: string[];
  onChange: (names: string[]) => void;
}) {
  const t = useTranslations("shared.pages.data");
  const options = useOptions();
  return (
    <View style={styles.field}>
      <Label>{t("shown")}</Label>
      <Note>{t("shownAbout")}</Note>
      {options.length > 0 ? (
        <Pick many label={t("shown")} options={options} chosen={names} onChange={onChange} />
      ) : (
        <Note>{t("none")}</Note>
      )}
      <NewData page={page} onMade={(v) => onChange([...names, v.name])} />
    </View>
  );
}

/** What the formulas of an answer follow: only what a formula can count. */
export function FollowsField({ names, onChange }: { names: string[]; onChange: (names: string[]) => void }) {
  const t = useTranslations("shared.pages.data");
  const options = useOptions(["number", "date", "switch", "places"]);
  return (
    <View style={styles.field}>
      <Label>{t("follows")}</Label>
      <Note>{t(options.length > 0 ? "followsAbout" : "noneToFollow")}</Note>
      {options.length > 0 && (
        <Pick many label={t("follows")} options={options} chosen={names} onChange={onChange} />
      )}
    </View>
  );
}

/** A widget with a place or a day of its own, or that of a value that other widgets follow too. */
export function FollowField({
  page,
  kind,
  name,
  onChange,
  children,
}: {
  page: Page;
  kind: "place" | "date" | "number";
  /** The value it follows; empty while it is being chosen, nothing when it has its own. */
  name?: string;
  onChange: (name: string | undefined) => void;
  /** Where its own is chosen. */
  children: ReactNode;
}) {
  const t = useTranslations("shared.pages.data");
  const options = useOptions([kind]);
  const shares = name !== undefined;
  return (
    <View style={styles.field}>
      <Segments
        label={t("whose")}
        value={shares ? "shared" : "own"}
        options={[
          { value: "own", label: t(`own.${kind}`) },
          { value: "shared", label: t("shared") },
        ]}
        onChange={(v) => onChange(v === "shared" ? (options[0]?.value ?? "") : undefined)}
      />
      {shares ? (
        <>
          <Label>{t("followed")}</Label>
          <Note>{t("followedAbout")}</Note>
          {options.length > 0 ? (
            <Pick
              label={t("followed")}
              options={options}
              chosen={name ? [name] : []}
              onChange={([one]) => one && onChange(one)}
            />
          ) : (
            <Note>{t("none")}</Note>
          )}
          <NewData page={page} kind={kind} onMade={(v) => onChange(v.name)} />
        </>
      ) : (
        children
      )}
    </View>
  );
}

/** Only the rows that match the data of the page: its column, then what it follows. */
export function WhereField({
  table,
  where,
  onChange,
}: {
  table: string;
  where: FollowedColumn[];
  onChange: (where: FollowedColumn[]) => void;
}) {
  const t = useTranslations("shared.pages.data");
  const { values } = usePageData();
  const fields = useTable(table)?.fields ?? [];
  const options = useOptions(Object.keys(COLUMNS_FOR));
  const columnsOf = (name: string) => {
    const kinds = COLUMNS_FOR[values.find((v) => v.name === name)?.kind ?? ""] ?? [];
    return fields.filter((f) => kinds.includes(f.kind));
  };
  const possible = options.find((o) => columnsOf(o.value).length > 0);
  const change = (i: number, by: Partial<FollowedColumn>) =>
    onChange(where.map((w, n) => (n === i ? { ...w, ...by } : w)));
  return (
    <View style={styles.field}>
      <Label>{t("where")}</Label>
      <Note>{t("whereAbout")}</Note>
      {where.map((w, i) => (
        <View key={i} style={styles.line}>
          <View style={styles.grow}>
            <Pick
              label={t("whereColumn", { n: i + 1 })}
              options={columnsOf(w.value).map((f) => ({ value: f.key, label: f.name }))}
              chosen={[w.field]}
              onChange={([field]) => field && change(i, { field })}
            />
          </View>
          <Note>=</Note>
          <View style={styles.grow}>
            <Pick
              label={t("whereValue", { n: i + 1 })}
              options={options}
              chosen={[w.value]}
              onChange={([value]) => {
                if (!value) return;
                const columns = columnsOf(value);
                // Another kind of data does not go with the same column.
                const field = columns.some((f) => f.key === w.field) ? w.field : columns[0]?.key;
                if (field) change(i, { value, field });
              }}
            />
          </View>
          <IconButton
            icon="trash"
            label={t("whereRemove", { n: i + 1 })}
            onPress={() => onChange(where.filter((_, n) => n !== i))}
          />
        </View>
      ))}
      {possible ? (
        <Actions>
          <Button
            small
            kind="light"
            icon="plus"
            label={t("whereAdd")}
            onPress={() =>
              onChange([...where, { value: possible.value, field: columnsOf(possible.value)[0]!.key }])
            }
          />
        </Actions>
      ) : (
        <Note>{t("whereNone")}</Note>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  field: { gap: 8 },
  line: { flexDirection: "row", alignItems: "center", gap: 8 },
  grow: { flex: 1 },
});
