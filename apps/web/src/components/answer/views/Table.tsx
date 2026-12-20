"use client";

import { ActionIcon, Pagination, TextInput, Tooltip, UnstyledButton } from "@mantine/core";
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
import { IconArrowDown, IconArrowUp, IconCheck, IconDownload, IconSearch, IconX } from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useDeferredValue, useMemo, useState } from "react";
import { utc } from "@bragnan/client/calendar";
import { download } from "@/lib/download";
import { Frame, Line, Tag, useAnswer, useWrite } from "./parts";

/** From this many rows, a search helps; past a page, the others are behind the pages. */
const SEARCH_FROM = 8;
const PAGE = 20;

/** Rows people sort, search and take away; the numbers may be formulas. */
export function Table({ title, columns, rows, total }: TableView) {
  const t = useTranslations("views");
  const locale = useLocale();
  const { scope } = useAnswer();
  const [search, setSearch] = useState("");
  const wanted = useDeferredValue(search);
  const [sort, setSort] = useState<Sort | null>(null);
  const [page, setPage] = useState(1);

  const worth = useMemo(() => worthOf({ columns, rows }, scope), [columns, rows, scope]);
  const shown = useMemo(() => arranged(worth, wanted, sort, locale), [worth, wanted, sort, locale]);
  const largest = largestOf(worth, columns);
  const pages = Math.ceil(shown.length / PAGE);
  const at = Math.min(page, Math.max(1, pages));
  const side = (c: TableColumn) => (isNumber(c) ? "end" : "start");
  const by = (c: number) => {
    setPage(1);
    setSort((s) => nextSort(s, c));
  };

  return (
    <Frame
      bare
      title={title}
      actions={
        <>
          {rows.length >= SEARCH_FROM && (
            <TextInput
              size="xs"
              w={180}
              maw="45vw"
              value={search}
              onChange={(e) => {
                setSearch(e.currentTarget.value);
                setPage(1);
              }}
              placeholder={t("search")}
              aria-label={t("search")}
              leftSection={<IconSearch size={14} aria-hidden="true" />}
            />
          )}
          <Tooltip label={t("export")}>
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={t("export")}
              onClick={() =>
                download(
                  `${title || t("table")}.csv`,
                  toCsv([columns.map((c) => c.label), ...shown]),
                  "text/csv",
                )
              }
            >
              <IconDownload size={16} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        </>
      }
    >
      <div className="markdown-table" role="group" aria-label={title ?? t("table")} tabIndex={0}>
        <table>
          <thead>
            <tr>
              {columns.map((column, c) => {
                const sorted = sort?.by === c ? (sort.down ? "descending" : "ascending") : "none";
                const Icon = sort?.by === c && sort.down ? IconArrowDown : IconArrowUp;
                return (
                  <th key={c} scope="col" aria-sort={sorted} style={{ textAlign: side(column) }}>
                    <UnstyledButton
                      className="view-sort"
                      data-end={side(column) === "end" || undefined}
                      onClick={() => by(c)}
                    >
                      {column.label}
                      <Icon size={13} aria-hidden="true" data-on={sort?.by === c || undefined} />
                    </UnstyledButton>
                  </th>
                );
              })}
            </tr>
          </thead>
          <tbody>
            {shown.slice((at - 1) * PAGE, at * PAGE).map((row, r) => (
              <tr key={r}>
                {row.map((cell, c) => (
                  <td key={c} style={{ textAlign: side(columns[c]!) }}>
                    <Value cell={cell} column={columns[c]!} largest={largest[c]!} />
                  </td>
                ))}
              </tr>
            ))}
            {shown.length === 0 && (
              <tr>
                <td colSpan={columns.length} className="text-muted">
                  {t("nothing")}
                </td>
              </tr>
            )}
          </tbody>
          {total && shown.length > 0 && (
            <tfoot>
              <tr>
                {columns.map((column, c) => (
                  <td key={c} style={{ textAlign: side(column) }}>
                    {isNumber(column) ? (
                      <Value cell={sumOf(shown, c)} column={{ ...column, type: "number" }} largest={0} />
                    ) : (
                      c === 0 && t("total")
                    )}
                  </td>
                ))}
              </tr>
            </tfoot>
          )}
        </table>
      </div>
      {pages > 1 && (
        <div className="mt-2 flex flex-wrap items-center justify-between gap-2 text-xs text-muted">
          {t("rows", { count: shown.length })}
          <Pagination
            size="xs"
            total={pages}
            value={at}
            onChange={setPage}
            getControlProps={(control) => ({ "aria-label": t(control === "next" ? "next" : "previous") })}
          />
        </div>
      )}
    </Frame>
  );
}

function Value({ cell, column, largest }: { cell: Cell; column: TableColumn; largest: number }) {
  const t = useTranslations("views");
  const write = useWrite();
  const format = useFormatter();
  if (cell === null || cell === "") return <span className="text-muted">–</span>;
  if (typeof cell === "boolean")
    return cell ? (
      <IconCheck size={16} color="var(--ok)" role="img" aria-label={t("yes")} />
    ) : (
      <IconX size={16} color="var(--muted)" role="img" aria-label={t("no")} />
    );
  if (typeof cell === "number") {
    const text = write(cell, column);
    if (column.type !== "bar") return <span className="tabular-nums">{text}</span>;
    const part = largest > 0 ? (Math.abs(cell) / largest) * 100 : 0;
    return (
      <span className="view-bar">
        <span aria-hidden="true" style={{ width: `${part}%` }} />
        <span className="tabular-nums">{text}</span>
      </span>
    );
  }
  if (column.type === "badge") return <Tag>{cell}</Tag>;
  if (column.type === "date" && /^\d{4}-\d{2}-\d{2}$/.test(cell))
    return format.dateTime(utc(cell), { dateStyle: "medium", timeZone: "UTC" });
  return <Line>{cell}</Line>;
}
