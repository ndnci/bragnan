"use client";

import { Button, Switch, UnstyledButton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconFileImport, IconPlus, IconTable } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useMe } from "@/lib/api";
import { useCan } from "@/lib/access";
import { errorMessage } from "@/lib/errors";
import { usePanelPage } from "@/lib/scrollMemory";
import { usePanelRoute, useUi } from "@/lib/store";
import { useTables, type DataTable } from "@/lib/tables";
import { useRelativeTime } from "@/lib/time";
import { InfoBadge, WordBadge } from "../Explain";
import { useWorkspaceLabel } from "../WorkspaceIcon";
import { ImportWindow } from "./tables/ImportWindow";
import { NewTable } from "./tables/NewTable";
import { TableMark } from "./tables/TableMark";
import { TableScreen } from "./tables/TableScreen";
import { ListSkeleton } from "./ui";

/** Tables (ADR-0182): the person's lists with the columns they chose, filled by them and by their assistant. */
export default function TablesPanel() {
  const at = usePanelRoute("tables");
  if (at.table) return <TableScreen key={at.table} id={at.table} view={at.view} row={at.row} />;
  return <AllTables />;
}

function AllTables() {
  const t = useTranslations("tables");
  const tc = useTranslations();
  usePanelPage(1, "all");
  const [archived, setArchived] = useState(false);
  const [making, setMaking] = useState(false);
  const [importing, setImporting] = useState(false);
  const tables = useTables(archived);
  const writes = useCan("write");
  if (tables.isError && !tables.data) return <Alert color="red">{errorMessage(tables.error, tc)}</Alert>;
  if (!tables.data) return <ListSkeleton rows={4} />;
  const add = writes && (
    <div className="flex flex-wrap gap-2" data-place-acts="screen">
      <Button
        variant="default"
        leftSection={<IconFileImport size={16} aria-hidden="true" />}
        onClick={() => setImporting(true)}
      >
        {t("import.button")}
      </Button>
      <Button leftSection={<IconPlus size={16} aria-hidden="true" />} onClick={() => setMaking(true)}>
        {t("new.button")}
      </Button>
    </div>
  );
  return (
    <div className="flex flex-col gap-4">
      {tables.data.length === 0 ? (
        <div className="flex flex-col items-center gap-3 px-6 py-12 text-center">
          <IconTable size={40} stroke={1.3} className="text-accent" aria-hidden="true" />
          <h3 className="m-0 text-base font-semibold">{t("none.title")}</h3>
          <p className="m-0 max-w-md text-sm text-muted">{t("none.about")}</p>
          {add}
        </div>
      ) : (
        <>
          <div className="flex flex-wrap items-center justify-between gap-3">
            <p className="m-0 max-w-xl text-xs text-muted">{t("intro")}</p>
            {add}
          </div>
          <ul className="m-0 grid list-none grid-cols-1 gap-3 p-0 sm:grid-cols-2">
            {tables.data.map((x) => (
              <TableCard key={x.id} table={x} />
            ))}
          </ul>
        </>
      )}
      <Switch
        size="xs"
        color="accent"
        label={t("showArchived")}
        checked={archived}
        onChange={(e) => setArchived(e.currentTarget.checked)}
      />
      {making && <NewTable onClose={() => setMaking(false)} />}
      {importing && <ImportWindow onClose={() => setImporting(false)} />}
    </div>
  );
}

function TableCard({ table }: { table: DataTable }) {
  const t = useTranslations("tables");
  const go = useUi((s) => s.go);
  const ago = useRelativeTime();
  const label = useWorkspaceLabel();
  const spaces = useMe().data?.workspaces ?? [];
  const space = spaces.find((w) => w.id === table.workspace_id);
  return (
    <li>
      <UnstyledButton
        className="flex h-full w-full items-start gap-3 rounded-2xl border border-line bg-bg p-4 hover:border-accent"
        onClick={() => go({ panel: "tables", table: table.id })}
      >
        <TableMark table={table} size={40} />
        <span className="flex min-w-0 flex-1 flex-col gap-1">
          <span className="flex items-start gap-2">
            <span className="min-w-0 flex-1 truncate text-sm font-semibold" dir="auto">
              {table.name}
            </span>
            {table.archived_at && (
              <InfoBadge size="xs" variant="light" color="gray" info={t("archivedInfo")}>
                {t("archived")}
              </InfoBadge>
            )}
            {space && space.kind !== "personal" && (
              <WordBadge size="xs" variant="light" tt="none">
                {label(space)}
              </WordBadge>
            )}
          </span>
          {table.description && (
            <span className="line-clamp-2 text-xs text-muted" dir="auto">
              {table.description}
            </span>
          )}
          <span className="text-xs text-muted">
            {t("rows", { count: table.rows })}
            {" · "}
            <time dateTime={table.updated_at}>{ago(table.updated_at)}</time>
          </span>
        </span>
      </UnstyledButton>
    </li>
  );
}
