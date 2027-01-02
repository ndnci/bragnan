/** The columns of a row, to fill in or to change. What names something of Bragnan is read here. */
import { useState } from "react";
import { Alert, StyleSheet, View } from "react-native";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import { useApi } from "@/state";
import { useFailure } from "../failure";
import {
  Actions,
  Button,
  Field as TextField,
  Label,
  Note,
  Notice,
  Row as Line,
  Screen,
  Toggle,
} from "../kit";
import { Pick, PickDate } from "../Pick";
import {
  canWrite,
  isEmpty,
  titleField,
  useWords,
  type Cell,
  type Cells,
  type Field,
  type Labels,
  type Row,
} from "./cells";
import { instantOf, numberOf, partsOf } from "./values";

type Table = Schemas["DataTableDetail"];

export function RowForm({
  table,
  row,
  labels,
  onClose,
}: {
  table: Table;
  /** Without it, a new one. */
  row?: Row;
  labels: Labels;
  onClose: () => void;
}) {
  const t = useTranslations("shared.tables");
  const tc = useTranslations("common");
  const api = useApi();
  const qc = useQueryClient();
  const failure = useFailure();
  const words = useWords();
  // Only what was touched is sent: a cell someone else changed meanwhile stays as they left it.
  const [cells, setCells] = useState<Cells>({});
  /** The columns where what is typed is not a value yet. */
  const [wrong, setWrong] = useState<ReadonlySet<string>>(new Set());
  const value = (f: Field) => (f.key in cells ? cells[f.key] : row?.cells[f.key]);
  const set = (f: Field, given: Cell) => {
    setWrong((was) => {
      const now = new Set(was);
      if (given === undefined) now.add(f.key);
      else now.delete(f.key);
      return now;
    });
    if (given !== undefined) setCells((c) => ({ ...c, [f.key]: given }));
  };
  const over = {
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ["tables"] });
      onClose();
    },
  };
  const save = useMutation({
    mutationFn: () =>
      unwrap(
        api.POST("/api/v1/tables/{id}/rows", {
          params: { path: { id: table.id } },
          body: { rows: [{ id: row?.id, cells }] as Schemas["TableRowRequest"][] },
        }),
      ),
    ...over,
  });
  const remove = useMutation({
    mutationFn: (id: string) =>
      unwrap(
        api.POST("/api/v1/tables/{id}/rows/delete", {
          params: { path: { id: table.id } },
          body: { rows: [id] },
        }),
      ),
    ...over,
  });
  const title = titleField(table.fields);
  const name = (row && title && words(title, row.cells[title.key], labels)) || t("untitled");
  const askDelete = (id: string) =>
    Alert.alert(t("deleteRow.action"), t("deleteRow.confirm", { name }), [
      { text: tc("cancel"), style: "cancel" },
      { text: t("deleteRow.action"), style: "destructive", onPress: () => remove.mutate(id) },
    ]);
  const missing = table.fields.filter((f) => f.required && canWrite(f) && isEmpty(value(f)));
  const nothing = !row && Object.values(cells).every(isEmpty);
  const failed = save.error ?? remove.error;
  const twice = failed instanceof ApiError && failed.fields.some((f) => f.code === "already_there");

  return (
    <Screen>
      {table.fields.map((f) => (
        <View key={f.id} style={styles.field}>
          {canWrite(f) && table.can_edit ? (
            <CellEditor field={f} value={value(f)} wrong={wrong.has(f.key)} onChange={(v) => set(f, v)} />
          ) : (
            <>
              <Note>{f.name}</Note>
              <Label muted={isEmpty(value(f))}>{words(f, value(f), labels) || "—"}</Label>
            </>
          )}
        </View>
      ))}
      {table.can_edit && table.fields.some((f) => !canWrite(f) && f.kind !== "formula") && (
        <Note>{t("elsewhere")}</Note>
      )}
      {failed && <Notice tone="danger">{twice ? t("twice") : failure(failed)}</Notice>}
      {table.can_edit && missing.length > 0 && !nothing && (
        <Notice>{t("missing", { fields: missing.map((f) => f.name).join(", ") })}</Notice>
      )}
      <Actions
        end
        start={
          row &&
          table.can_edit && (
            <Button
              kind="danger"
              icon="trash"
              label={t("deleteRow.action")}
              busy={remove.isPending}
              onPress={() => askDelete(row.id)}
            />
          )
        }
      >
        <Button kind="neutral" label={tc("cancel")} onPress={onClose} />
        {table.can_edit && (
          <Button
            label={tc("save")}
            busy={save.isPending}
            disabled={Object.keys(cells).length === 0 || nothing || missing.length > 0 || wrong.size > 0}
            onPress={() => save.mutate()}
          />
        )}
      </Actions>
    </Screen>
  );
}

interface Writing {
  field: Field;
  label: string;
  value: Cell;
  /** What is typed is not a value of the column yet. */
  wrong: boolean;
  /** `null` empties the cell; `undefined` says that what is typed is not a value. */
  onChange: (value: Cell) => void;
}

/** Where a cell is written, as its column asks. */
export function CellEditor({ field: f, value, wrong, onChange }: Omit<Writing, "label">) {
  const t = useTranslations("shared.tables");
  const label = f.required ? `${f.name} *` : f.name;
  const choices = (f.options.choices ?? []).map((c) => ({ value: c.id ?? "", label: c.name }));
  switch (f.kind) {
    case "checkbox":
      return (
        <Line>
          <View style={styles.grow}>
            <Label>{f.name}</Label>
          </View>
          <Toggle label={f.name} value={value === true} onChange={onChange} />
        </Line>
      );
    case "choice":
      return (
        <>
          <Note>{label}</Note>
          <Pick
            label={f.name}
            options={f.required ? choices : [{ value: "", label: t("without") }, ...choices]}
            chosen={typeof value === "string" ? [value] : []}
            onChange={([one]) => onChange(one || null)}
          />
        </>
      );
    case "tags":
      return (
        <>
          <Note>{label}</Note>
          <Pick
            many
            label={f.name}
            options={choices}
            chosen={Array.isArray(value) ? value : []}
            onChange={(several) => onChange(several.length > 0 ? several : null)}
          />
        </>
      );
    case "date":
      return (
        <>
          <Note>{label}</Note>
          <PickDate label={f.name} value={typeof value === "string" ? value : ""} onChange={onChange} />
          {!isEmpty(value) && !f.required && (
            <Button small kind="plain" label={t("clear")} onPress={() => onChange(null)} />
          )}
        </>
      );
    case "date_time":
      return <Moment field={f} label={label} value={value} wrong={wrong} onChange={onChange} />;
    case "number":
    case "money":
      return <NumberField field={f} label={label} value={value} wrong={wrong} onChange={onChange} />;
    default:
      return (
        <TextField
          label={label}
          value={typeof value === "string" ? value : ""}
          onChangeText={(text) => onChange(text || null)}
          multiline={f.kind === "long_text"}
          keyboardType={
            f.kind === "email"
              ? "email-address"
              : f.kind === "phone"
                ? "phone-pad"
                : f.kind === "url"
                  ? "url"
                  : "default"
          }
          autoCapitalize={f.kind === "email" || f.kind === "url" ? "none" : "sentences"}
          autoCorrect={f.kind !== "email" && f.kind !== "url"}
        />
      );
  }
}

function NumberField({ field: f, label, value, wrong, onChange }: Writing) {
  const t = useTranslations("shared.tables");
  const [text, setText] = useState(typeof value === "number" ? String(value) : "");
  const unit = f.kind === "money" ? f.options.currency : f.options.unit;
  return (
    <>
      <TextField
        label={unit ? `${label} (${unit})` : label}
        value={text}
        onChangeText={(said) => {
          setText(said);
          onChange(numberOf(said));
        }}
        keyboardType="numbers-and-punctuation"
      />
      {wrong && <Notice>{t("notNumber")}</Notice>}
    </>
  );
}

function Moment({ field: f, label, value, wrong, onChange }: Writing) {
  const t = useTranslations("shared.tables");
  const [{ day, time }, setAt] = useState(() => partsOf(typeof value === "string" ? value : ""));
  const change = (at: { day: string; time: string }) => {
    setAt(at);
    onChange(instantOf(at.day, at.time));
  };
  return (
    <>
      <Note>{label}</Note>
      <PickDate label={f.name} value={day} onChange={(d) => change({ day: d, time })} />
      {day !== "" && (
        <TextField
          label={t("hour")}
          placeholder="09:00"
          value={time}
          onChangeText={(h) => change({ day, time: h })}
          keyboardType="numbers-and-punctuation"
          maxLength={5}
        />
      )}
      {wrong && <Notice>{t("notHour")}</Notice>}
      {day !== "" && !f.required && (
        <Button small kind="plain" label={t("clear")} onPress={() => change({ day: "", time: "" })} />
      )}
    </>
  );
}

const styles = StyleSheet.create({
  field: { gap: 6 },
  grow: { flex: 1 },
});
