"use client";

import "./corona.css";
import { Button, Modal, SegmentedControl, TextInput } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import {
  IconArrowLeft,
  IconChevronLeft,
  IconChevronRight,
  IconSearch,
  IconTable,
  IconTopologyStar3,
} from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useBudgets,
  useCancelRun,
  useHelpers,
  type HelperState,
  type RequestHelper,
  type RequestHelpers,
} from "@/lib/api";
import { formatMoney } from "@bragnan/client/money";
import { useUi } from "@/lib/store";
import { confirmAction } from "../Confirm";
import { useFormOpen } from "../FormModal";
import { RunDetail } from "../panels/activity/RunDetail";
import { Empty, ListSkeleton, useNotify } from "../panels/ui";
import { Select } from "../Select";
import { HelpersNetwork } from "./HelpersNetwork";
import { HelpersTable } from "./HelpersTable";
import { useHelperName } from "./words";

const STATES = ["working", "waiting", "done", "failed"] as const satisfies readonly HelperState[];
const SORTS = ["state", "time", "tokens", "cost"] as const;
const VIEWS = { network: IconTopologyStar3, table: IconTable } as const;
type View = keyof typeof VIEWS;
/** Shown at once: what the three rings of the network hold. */
const PAGE = 60;

/** Every helper of a request (ADR-0123): what each does and used, one of them in full, and a stop for each. */
export function HelpersWindow({
  runId,
  helper,
  busy,
}: {
  runId: string;
  /** The one that is open. */
  helper: string | null;
  busy: boolean;
}) {
  const t = useTranslations("helpers");
  const tc = useTranslations("common");
  const formOpen = useFormOpen();
  const close = useUi((s) => s.closeHelpers);
  const open = useUi((s) => s.openHelpers);
  return (
    <Modal
      opened
      onClose={close}
      size={980}
      className="panel-modal"
      centered
      closeOnEscape={!formOpen}
      title={<span className="text-[19px] font-semibold tracking-[-0.4px]">{t("title")}</span>}
      closeButtonProps={{ "aria-label": tc("close") }}
    >
      <div className="flex min-h-[440px] flex-col gap-4" data-testid="helpers-window">
        {helper ? (
          <>
            <Button
              size="compact-sm"
              variant="subtle"
              className="self-start"
              leftSection={<IconArrowLeft size={15} className="rtl:-scale-x-100" aria-hidden="true" />}
              onClick={() => open(runId)}
            >
              {t("all")}
            </Button>
            <One runId={runId} id={helper} busy={busy} />
          </>
        ) : (
          <All runId={runId} busy={busy} onOpen={(id) => open(runId, id)} />
        )}
      </div>
    </Modal>
  );
}

/** One helper as Activity tells a request: its steps and what it used. */
function One({ runId, id, busy }: { runId: string; id: string; busy: boolean }) {
  const name = useHelperName();
  // Usually among those on screen a moment ago; without it, its steps still say what it does.
  const found = useHelpers(runId, { limit: 200 }, busy).data?.helpers.find((h) => h.id === id);
  return (
    <RunDetail
      id={id}
      heading={
        found && (
          <h3 className="m-0 break-words text-[15px] font-semibold" dir="auto">
            {name(found)}
          </h3>
        )
      }
    />
  );
}

function All({ runId, busy, onOpen }: { runId: string; busy: boolean; onOpen: (id: string) => void }) {
  const t = useTranslations("helpers");
  const notify = useNotify();
  const qc = useQueryClient();
  const name = useHelperName();
  const cancel = useCancelRun();
  const currency = useBudgets().data?.currency ?? null;
  const [view, setView] = useState<View>("network");
  const [q, setQ] = useState("");
  const [words] = useDebouncedValue(q.trim(), 250);
  const [state, setState] = useState<HelperState | null>(null);
  const [sort, setSort] = useState<string>("state");
  const [page, setPage] = useState(0);
  const { data, isError } = useHelpers(
    runId,
    { state, q: words, sort, limit: PAGE, offset: page * PAGE },
    busy,
  );
  if (isError) return <Empty>{t("missing")}</Empty>;
  if (!data) return <ListSkeleton rows={5} />;

  const stop = async (h: RequestHelper) => {
    const sure = await confirmAction({
      message: t("stopSure", { name: name(h) }),
      confirmLabel: t("stop"),
      danger: true,
    });
    if (!sure) return;
    cancel.mutate(h.id, {
      onError: notify.error,
      onSettled: () => void qc.invalidateQueries({ queryKey: ["runs", "helpers", runId] }),
    });
  };
  const last = Math.max(0, Math.ceil(data.found / PAGE) - 1);
  const from = page * PAGE + 1;
  return (
    <>
      <Totals totals={data.totals} currency={currency} />
      <div className="flex flex-wrap items-end gap-3">
        <TextInput
          className="min-w-[180px] flex-1 max-sm:basis-full"
          size="xs"
          label={t("search")}
          leftSection={<IconSearch size={14} aria-hidden="true" />}
          maxLength={200}
          value={q}
          onChange={(e) => {
            setQ(e.currentTarget.value);
            setPage(0);
          }}
        />
        <Select
          className="max-sm:min-w-0 max-sm:flex-1 max-sm:basis-[45%] sm:min-w-[150px]"
          size="xs"
          label={t("state")}
          placeholder={t("anyState")}
          clearable
          data={STATES.map((s) => ({ value: s, label: t(`states.${s}`) }))}
          value={state}
          onChange={(v) => {
            setState(STATES.find((s) => s === v) ?? null);
            setPage(0);
          }}
        />
        <Select
          className="max-sm:min-w-0 max-sm:flex-1 max-sm:basis-[45%] sm:min-w-[170px]"
          size="xs"
          label={t("sort")}
          allowDeselect={false}
          data={SORTS.map((s) => ({ value: s, label: t(`sorts.${s}`) }))}
          value={sort}
          onChange={(v) => {
            setSort(v ?? "state");
            setPage(0);
          }}
        />
        <SegmentedControl
          data-views
          size="xs"
          className="max-sm:w-full"
          value={view}
          onChange={(v) => setView(v as View)}
          aria-label={t("view")}
          data={(["network", "table"] as const).map((v) => {
            const Icon = VIEWS[v];
            return {
              value: v,
              label: (
                <span className="inline-flex items-center gap-1">
                  <Icon size={14} aria-hidden="true" />
                  {t(`views.${v}`)}
                </span>
              ),
            };
          })}
        />
      </div>
      {data.helpers.length === 0 ? (
        <Empty>{t(data.totals.all === 0 ? "none" : "noMatch")}</Empty>
      ) : view === "network" ? (
        <HelpersNetwork helpers={data.helpers} onOpen={onOpen} />
      ) : (
        <HelpersTable
          helpers={data.helpers}
          currency={currency}
          stopping={cancel.isPending ? (cancel.variables ?? null) : null}
          onOpen={onOpen}
          onStop={(h) => void stop(h)}
        />
      )}
      {last > 0 && (
        <div className="flex items-center justify-between gap-3 text-xs text-muted">
          <span role="status">
            {t("shown", { from, to: from + data.helpers.length - 1, total: data.found })}
          </span>
          <span className="flex gap-2">
            <Button
              size="compact-xs"
              variant="default"
              disabled={page === 0}
              // “1 to 50 of 120” is written beside it.
              data-reason-shown
              leftSection={<IconChevronLeft size={13} className="rtl:-scale-x-100" aria-hidden="true" />}
              onClick={() => setPage(page - 1)}
            >
              {t("before")}
            </Button>
            <Button
              size="compact-xs"
              variant="default"
              disabled={page >= last}
              // “1 to 50 of 120” is written beside it.
              data-reason-shown
              rightSection={<IconChevronRight size={13} className="rtl:-scale-x-100" aria-hidden="true" />}
              onClick={() => setPage(page + 1)}
            >
              {t("after")}
            </Button>
          </span>
        </div>
      )}
    </>
  );
}

function Totals({ totals, currency }: { totals: RequestHelpers["totals"]; currency: string | null }) {
  const t = useTranslations("helpers");
  const format = useFormatter();
  const tiles: [string, string][] = [
    ...STATES.map((s): [string, string] => [t(`states.${s}`), format.number(totals[s])]),
    [t("columns.tokens"), format.number(totals.tokens, { notation: "compact", maximumFractionDigits: 1 })],
    ...(currency && totals.cost_micros > 0
      ? [[t("columns.cost"), formatMoney(format, totals.cost_micros, currency)] as [string, string]]
      : []),
  ];
  return (
    <dl className="m-0 flex flex-wrap gap-2" data-testid="helpers-totals">
      {tiles.map(([label, value]) => (
        <div key={label} className="min-w-[92px] flex-1 rounded-xl border border-line px-3 py-2">
          <dt className="text-[11px] text-muted">{label}</dt>
          <dd className="m-0 text-[17px] font-semibold tabular-nums">{value}</dd>
        </div>
      ))}
    </dl>
  );
}
