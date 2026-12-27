"use client";

import { Button, Skeleton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconPlus } from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { addDays, utc, weekStartOf } from "@bragnan/client/calendar";
import { errorMessage } from "@/lib/errors";
import { usePhone } from "@/lib/screen";
import {
  cellsOf,
  MOST_ROWS,
  titleField,
  useRows,
  type Cells,
  type Field,
  type Row,
  type TableDetail,
  type ViewConfig,
} from "@/lib/tables";
import { useTimeZone, zonedParts, zonedToIso } from "@/lib/zoned";
import { FormModal } from "../../FormModal";
import { byDay, daysOf, type Item } from "../calendar/layout";
import { MonthNav } from "../calendar/MonthNav";
import { Entry, MonthView } from "../calendar/MonthView";
import { Empty } from "../ui";
import { useWords } from "./CellView";
import { inkOf } from "./kinds";
import { NewRow } from "./RowWindow";

/** When a row starts that is added from a day, in a column that holds the time too. */
const MORNING = "09:00";

/** The rows on the day that one of their columns says, a month at a time. */
export function CalendarView({
  table,
  field,
  filter,
  onOpen,
}: {
  table: TableDetail;
  /** The date that places a row. */
  field: Field;
  filter: ViewConfig["filter"];
  onOpen: (row: string) => void;
}) {
  const t = useTranslations("tables");
  const tc = useTranslations();
  const format = useFormatter();
  const locale = useLocale();
  const phone = usePhone();
  const tz = useTimeZone();
  const words = useWords();
  const today = zonedParts(new Date(), tz).date;
  const [month, setMonth] = useState(today.slice(0, 7));
  const [day, setDay] = useState<string | null>(null);
  const [adding, setAdding] = useState<Cells | null>(null);
  const days = daysOf("month", `${month}-01`, weekStartOf(locale));
  const rows = useRows(table.id, {
    filter: { ...filter, days: { field: field.key, from: days[0]!, to: days.at(-1)! } },
    sort: [{ field: field.key, descending: false }],
    limit: MOST_ROWS,
    offset: 0,
  });
  const name = titleField(table.fields);
  const state = table.fields.find((f) => f.kind === "choice");
  const labels = rows.data?.labels ?? {};
  const itemOf = (row: Row): Item[] => {
    const at = row.cells[field.key];
    if (typeof at !== "string") return [];
    const choice = state?.options.choices?.find((c) => c.id === row.cells[state.key]);
    const whole = field.kind === "date";
    const start = whole ? utc(at).getTime() : new Date(at).getTime();
    return [
      {
        key: row.id,
        kind: "event",
        id: row.id,
        title: (name && words(name, row.cells[name.key], labels)) || t("untitled"),
        allDay: whole,
        start,
        end: start,
        startDate: whole ? at : undefined,
        endDate: whole ? addDays(at, 1) : undefined,
        color: choice ? inkOf(choice.color) : "var(--accent)",
        writable: false,
        recurring: false,
        tentative: false,
      },
    ];
  };
  const items = (rows.data?.rows ?? []).map(cellsOf).flatMap(itemOf);
  const edits = table.can_edit && !table.archived_at;
  const ofDay = day ? (byDay(items, tz).get(day) ?? []) : [];

  return (
    <div className="flex flex-col gap-3">
      <MonthNav id="calendar-title" month={month} now={today.slice(0, 7)} onMonth={setMonth} />
      {rows.isError && !rows.data && <Alert color="red">{errorMessage(rows.error, tc)}</Alert>}
      {rows.data && rows.data.total > rows.data.rows.length && (
        <Alert color="gray">
          {t("looks.someOnly", { count: rows.data.rows.length, total: rows.data.total })}
        </Alert>
      )}
      {!rows.data && !rows.isError ? (
        <Skeleton height={420} radius="lg" />
      ) : (
        <MonthView
          days={days}
          month={month}
          today={today}
          items={items}
          tz={tz}
          compact={phone}
          onOpen={(item) => onOpen(item.id)}
          onDay={setDay}
        />
      )}
      <FormModal
        opened={day !== null}
        onClose={() => setDay(null)}
        title={day ? format.dateTime(utc(day), { dateStyle: "full", timeZone: "UTC" }) : ""}
        size="sm"
      >
        <div className="flex flex-col gap-3">
          {ofDay.length === 0 ? (
            <Empty>{t("looks.noRowThatDay")}</Empty>
          ) : (
            <ul className="m-0 flex list-none flex-col gap-1.5 p-0 [&_button]:py-1.5 [&_button]:text-sm">
              {ofDay.map((item) => (
                <li key={item.key}>
                  <Entry item={item} tz={tz} onOpen={(i) => onOpen(i.id)} />
                </li>
              ))}
            </ul>
          )}
          {edits && day && (
            <Button
              variant="light"
              leftSection={<IconPlus size={15} aria-hidden="true" />}
              onClick={() => {
                setAdding({ [field.key]: field.kind === "date" ? day : zonedToIso(day, MORNING, tz) });
                setDay(null);
              }}
            >
              {t("addRow")}
            </Button>
          )}
        </div>
      </FormModal>
      {adding && <NewRow table={table} start={adding} onClose={() => setAdding(null)} />}
    </div>
  );
}
