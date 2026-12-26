"use client";

import { useTranslations } from "next-intl";
import { useUi } from "@/lib/store";
import { useTable, useTables } from "@/lib/tables";
import { Select } from "../../Select";
import { inkOf, KIND_ICONS } from "../tables/kinds";
import { TableMark } from "../tables/TableMark";

export const ROW_ADDED = "table.row_added";
export const VALUE_SET = "table.value_set";

/** What is followed in a table: every new row, or a column that takes a value. */
export type Followed = { table_id: string; field: string; value: string };

/** The filter of the event, without what this kind of event does not need. */
export const followedFilter = (kind: string, { table_id, field, value }: Followed) =>
  kind === VALUE_SET ? { table_id, field, value } : { table_id };

export function TableTrigger({
  kind,
  followed,
  errors,
  onChange,
}: {
  kind: string;
  followed: Followed;
  errors: Record<string, string>;
  onChange: (followed: Followed) => void;
}) {
  const t = useTranslations("automations");
  const go = useUi((s) => s.go);
  const tables = useTables();
  const table = useTable(kind === VALUE_SET ? followed.table_id : null);
  const mine = tables.data?.filter((one) => one.can_edit);
  // Those whose values are known: a choice, tags, a box.
  const fields = (table.data?.fields ?? []).filter(
    (f) => f.kind === "choice" || f.kind === "tags" || f.kind === "checkbox",
  );
  const field = fields.find((f) => f.key === followed.field);
  const values =
    field?.kind === "checkbox"
      ? [
          { value: "true", label: t("table.ticked") },
          { value: "false", label: t("table.unticked") },
        ]
      : (field?.options.choices ?? []).map((c) => ({
          value: c.id ?? "",
          label: c.name,
          icon: (
            <span
              className="size-2.5 shrink-0 rounded-full"
              style={{ background: inkOf(c.color ?? "") }}
              aria-hidden="true"
            />
          ),
        }));
  return (
    <>
      <Select
        size="xs"
        label={t("fields.table")}
        data={(mine ?? []).map((one) => ({
          value: one.id,
          label: one.name,
          icon: <TableMark table={one} size={18} />,
        }))}
        value={mine?.some((one) => one.id === followed.table_id) ? followed.table_id : null}
        allowDeselect={false}
        placeholder={t("table.choose")}
        nothingFoundMessage={t("table.none")}
        error={errors["event_filter.table_id"] ?? errors.event_filter}
        actions={[{ label: t("table.make"), run: () => go({ panel: "tables" }) }]}
        onChange={(id) => id && onChange({ table_id: id, field: "", value: "" })}
      />
      {kind === VALUE_SET && followed.table_id && (
        <>
          <Select
            size="xs"
            label={t("fields.column")}
            data={fields.map((f) => {
              const Icon = KIND_ICONS[f.kind];
              return { value: f.key, label: f.name, icon: <Icon size={13} aria-hidden="true" /> };
            })}
            value={field?.key ?? null}
            allowDeselect={false}
            description={t("table.columnHelp")}
            inputWrapperOrder={["label", "input", "description", "error"]}
            nothingFoundMessage={t("table.noColumn")}
            error={errors["event_filter.field"]}
            onChange={(key) => key && onChange({ ...followed, field: key, value: "" })}
          />
          {field && (
            <Select
              size="xs"
              label={t("fields.takes")}
              data={values}
              value={values.some((v) => v.value === followed.value) ? followed.value : null}
              allowDeselect={false}
              error={errors["event_filter.value"]}
              onChange={(value) => value && onChange({ ...followed, value })}
            />
          )}
        </>
      )}
      <p className="m-0 text-xs text-muted sm:col-span-2">{t("table.quiet")}</p>
    </>
  );
}
