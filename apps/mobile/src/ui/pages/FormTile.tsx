/** The columns of a table to fill in on a page: a press adds the row, without opening the table. */
import { useState } from "react";
import { View } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { BUTTON_WORDS, type TileConfig } from "@bragnan/client/pages";
import { askedFields, fillable, isBlank, lacking } from "@bragnan/client/tableForm";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "../failure";
import { Actions, Button, Field, Note, Notice } from "../kit";
import { Pick } from "../Pick";
import { canWrite, type Cells } from "../tables/cells";
import { CellEditor } from "../tables/RowForm";
import { TableFields, type Part } from "./fields";
import { Failed } from "./parts";
import { useTable } from "./ValueForm";
import { TileSkeleton } from "./Waiting";

export function FormTile({ id, config }: { id: string; config: TileConfig }) {
  const api = useApi();
  const { instance } = useApp();
  const table = useQuery({
    queryKey: ["tables", instance?.id, id],
    queryFn: () => unwrap(api.GET("/api/v1/tables/{id}", { params: { path: { id } } })),
  });
  if (table.isError && !table.data) return <Failed error={table.error} />;
  if (!table.data) return <TileSkeleton kind="form" />;
  return <Asked table={table.data} config={config} />;
}

function Asked({ table, config }: { table: Schemas["DataTableDetail"]; config: TileConfig }) {
  const t = useTranslations("shared.tables");
  const api = useApi();
  const qc = useQueryClient();
  const failure = useFailure();
  const [cells, setCells] = useState<Cells>({});
  /** The columns where what is typed is not a value yet. */
  const [wrong, setWrong] = useState<ReadonlySet<string>>(new Set());
  /** How many rows were added: the fields begin again, and what was done is said. */
  const [added, setAdded] = useState(0);
  const save = useMutation({
    mutationFn: () =>
      unwrap(
        api.POST("/api/v1/tables/{id}/rows", {
          params: { path: { id: table.id } },
          body: { rows: [{ cells }] as Schemas["TableRowRequest"][] },
        }),
      ),
    onSuccess: () => {
      setCells({});
      setWrong(new Set());
      setAdded((n) => n + 1);
      // The data of the page may be counted in it.
      for (const of of ["tables", "values"]) void qc.invalidateQueries({ queryKey: [of] });
    },
  });
  if (!table.can_edit || table.archived_at)
    return <Note>{t(table.archived_at ? "archivedInfo" : "readOnly")}</Note>;
  const fields = askedFields(table.fields, config.fields);
  const here = fields.filter(canWrite);
  const lacks = lacking(fields, cells);
  const blank = isBlank(cells);
  return (
    <View style={{ gap: 12 }}>
      <View key={added} style={{ gap: 12 }}>
        {here.map((f) => (
          <View key={f.id} style={{ gap: 6 }}>
            <CellEditor
              field={f}
              value={cells[f.key]}
              wrong={wrong.has(f.key)}
              onChange={(value) => {
                setWrong(
                  (was) =>
                    new Set([...was].filter((k) => k !== f.key).concat(value === undefined ? f.key : [])),
                );
                if (value !== undefined) setCells((c) => ({ ...c, [f.key]: value }));
              }}
            />
          </View>
        ))}
      </View>
      {here.length < fields.length && <Note>{t("elsewhere")}</Note>}
      {save.isError && <Notice tone="danger">{failure(save.error)}</Notice>}
      {!blank && lacks.length > 0 && (
        <Note>{t("missing", { fields: lacks.map((f) => f.name).join(", ") })}</Note>
      )}
      {added > 0 && blank && <Note>{t("rowAdded")}</Note>}
      <Actions end>
        <Button
          icon="plus"
          label={config.button || t("add")}
          busy={save.isPending}
          disabled={blank || lacks.length > 0 || wrong.size > 0}
          onPress={() => save.mutate()}
        />
      </Actions>
    </View>
  );
}

/** The table a form adds to, the columns it asks for, and the words of its button. */
export function FormFields({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.tile");
  const tt = useTranslations("shared.tables");
  const fields = fillable(useTable(config.table_id)?.fields ?? []);
  return (
    <>
      <TableFields
        writes
        config={config}
        onChange={({ table_id }) => onChange({ ...(table_id && { table_id }), button: config.button })}
      />
      {fields.length > 0 && (
        <View style={{ gap: 6 }}>
          <Pick
            many
            titled
            label={t("formFields")}
            options={fields.map((f) => ({
              value: f.key,
              label: f.name,
              note: f.required ? t("formNeeded") : undefined,
            }))}
            chosen={(config.fields ?? []).filter((key) => fields.some((f) => f.key === key))}
            onChange={(keys) => onChange({ ...config, fields: keys.length ? keys : undefined })}
          />
          <Note>
            {config.fields?.length ? t("formFieldsAbout") : `${t("formAll")}. ${t("formFieldsAbout")}`}
          </Note>
        </View>
      )}
      <Field
        label={t("formButton")}
        placeholder={tt("add")}
        maxLength={BUTTON_WORDS}
        value={config.button ?? ""}
        onChangeText={(button) => onChange({ ...config, button: button || undefined })}
      />
    </>
  );
}
