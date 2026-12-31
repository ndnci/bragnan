"use client";

import { ActionIcon, Switch, TextInput, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconArrowDown,
  IconArrowsSort,
  IconArrowUp,
  IconClockExclamation,
  IconPlayerStop,
  IconSearch,
} from "@tabler/icons-react";
import { useFormatter, useNow, useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { DisabledReason } from "@/components/Explain";
import { useSpent } from "@/components/helpers/words";
import { Select } from "@/components/Select";
import { useMe, useServerWork, useStopWork, type ServerWork, type ServerWorkState } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { roundDuration, shownWork, type WorkSort } from "@/lib/serverWork";
import { Card, Empty, ListSkeleton, useNotify } from "../ui";
import { useKindName } from "./words";

const STATES = ["running", "waiting", "planned", "failed"] as const satisfies readonly ServerWorkState[];
const SORTABLE = ["what", "person", "state", "since"] as const satisfies readonly WorkSort[];

const TONES: Record<ServerWorkState, string> = {
  running: "var(--accent)",
  waiting: "var(--warn)",
  planned: "var(--muted)",
  failed: "var(--danger)",
};

/** Everything the server works on, whoever it is for, with a stop for each. */
export function WorkInProgress() {
  const t = useTranslations("work");
  const tc = useTranslations();
  const me = useMe().data?.user.id;
  const read = useServerWork();
  const stop = useStopWork();
  const notify = useNotify();
  const name = useKindName();
  const [words, setWords] = useState("");
  const [state, setState] = useState<ServerWorkState | null>(null);
  const [person, setPerson] = useState<string | null>(null);
  const [late, setLate] = useState(false);
  const [sort, setSort] = useState<{ by: WorkSort; descending: boolean }>({ by: "state", descending: false });

  const work = read.data?.work;
  const people = useMemo(() => {
    const found = new Map((work ?? []).flatMap((w) => (w.person_id ? [[w.person_id, w.person ?? ""]] : [])));
    return [...found].map(([value, label]) => ({ value, label }));
  }, [work]);
  if (read.isError) return <Alert color="red">{errorMessage(read.error, tc)}</Alert>;
  const shown = shownWork(work ?? [], { words, state, person, late }, sort, name);

  const onStop = async (w: ServerWork) => {
    const what = name(w.kind);
    const sure = await confirmAction({
      message: w.person
        ? // Only the owner of a request is told, and not by themselves.
          t(w.source === "request" && w.person_id !== me ? "stopSureOf" : "stopSureFor", {
            what,
            person: w.person,
          })
        : t(w.source === "job" ? "stopSureServer" : "stopSure", { what }),
      confirmLabel: t("stop"),
      danger: true,
    });
    if (sure) stop.mutate(w, { onSuccess: () => notify.saved(t("stopped")), onError: notify.error });
  };

  return (
    <Card id="server-work" title={t("title")} intro={t("intro")}>
      <div className="flex flex-wrap items-end gap-3">
        <TextInput
          className="min-w-[180px] flex-1 max-sm:basis-full"
          size="xs"
          label={t("search")}
          leftSection={<IconSearch size={14} aria-hidden="true" />}
          maxLength={200}
          value={words}
          onChange={(e) => setWords(e.currentTarget.value)}
        />
        <Select
          className="max-sm:min-w-0 max-sm:flex-1 max-sm:basis-[45%] sm:min-w-[150px]"
          size="xs"
          label={t("columns.state")}
          placeholder={t("anyState")}
          clearable
          data={STATES.map((s) => ({ value: s, label: t(`states.${s}`) }))}
          value={state}
          onChange={(v) => setState(STATES.find((s) => s === v) ?? null)}
        />
        <Select
          className="max-sm:min-w-0 max-sm:flex-1 max-sm:basis-[45%] sm:min-w-[170px]"
          size="xs"
          label={t("columns.person")}
          placeholder={t("anyone")}
          clearable
          data={people}
          value={person}
          onChange={setPerson}
        />
        <Switch
          size="xs"
          className="pb-1.5"
          label={t("lateOnly", { count: read.data?.late ?? 0 })}
          checked={late}
          onChange={(e) => setLate(e.currentTarget.checked)}
        />
      </div>
      {!work ? (
        <ListSkeleton rows={4} />
      ) : shown.length === 0 ? (
        <Empty>{t(work.length === 0 ? "none" : "nothingFits")}</Empty>
      ) : (
        <WorkTable work={shown} sort={sort} onSort={setSort} onStop={onStop} stopping={stop} />
      )}
      {read.data && read.data.total > read.data.work.length && (
        <p className="m-0 text-xs text-muted">
          {t("partly", { shown: read.data.work.length, total: read.data.total })}
        </p>
      )}
    </Card>
  );
}

function WorkTable({
  work,
  sort,
  onSort,
  onStop,
  stopping,
}: {
  work: ServerWork[];
  sort: { by: WorkSort; descending: boolean };
  onSort: (sort: { by: WorkSort; descending: boolean }) => void;
  onStop: (w: ServerWork) => void;
  stopping: ReturnType<typeof useStopWork>;
}) {
  const t = useTranslations("work");
  const head = "whitespace-nowrap px-3 py-2 text-start text-xs font-medium text-muted";
  return (
    <div className="overflow-x-auto rounded-xl border border-line">
      <table className="w-full border-collapse text-sm max-sm:table-fixed" data-testid="server-work-table">
        <caption className="sr-only">{t("title")}</caption>
        <thead className="max-sm:hidden">
          <tr className="border-b border-line bg-surface">
            {SORTABLE.map((c) => {
              const on = sort.by === c;
              const Arrow = on ? (sort.descending ? IconArrowDown : IconArrowUp) : IconArrowsSort;
              return (
                <th
                  key={c}
                  scope="col"
                  className={head}
                  aria-sort={on ? (sort.descending ? "descending" : "ascending") : undefined}
                >
                  <button
                    type="button"
                    className="flex cursor-pointer items-center gap-1 border-0 bg-transparent p-0 text-xs font-medium text-muted hover:text-ink"
                    onClick={() => onSort({ by: c, descending: on && !sort.descending })}
                  >
                    {t(`columns.${c}`)}
                    <Arrow size={13} aria-hidden="true" className={on ? "text-accent" : "opacity-50"} />
                  </button>
                </th>
              );
            })}
            <th scope="col" className={head}>
              <Tooltip label={t("expectedInfo")} multiline maw={260}>
                <span tabIndex={0}>{t("columns.expected")}</span>
              </Tooltip>
            </th>
            <th scope="col" className={head}>
              {t("columns.attempts")}
            </th>
            <th scope="col" className={head}>
              <span className="sr-only">{t("stop")}</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {work.map((w) => (
            <WorkRow
              key={`${w.source}-${w.id}`}
              work={w}
              onStop={onStop}
              stopping={stopping.isPending && stopping.variables?.id === w.id}
            />
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** Since when, or in how long; seconds count, so it is not the usual "a minute ago". */
function useSince() {
  const t = useTranslations("work");
  const spent = useSpent();
  const now = useNow({ updateInterval: 5_000 });
  return (w: ServerWork) => {
    const ms = now.getTime() - Date.parse(w.since);
    return w.state === "planned" ? t("in", { time: spent(Math.max(0, -ms)) }) : spent(ms);
  };
}

function WorkRow({
  work: w,
  onStop,
  stopping,
}: {
  work: ServerWork;
  onStop: (w: ServerWork) => void;
  stopping: boolean;
}) {
  const t = useTranslations("work");
  const format = useFormatter();
  const name = useKindName();
  const since = useSince();
  const what = name(w.kind);
  const cell = "whitespace-nowrap px-3 py-2 align-middle text-muted tabular-nums max-sm:hidden";
  const usual = w.expected_secs == null ? null : roundDuration(w.expected_secs);
  const expected = usual
    ? format.number(usual.value, { style: "unit", unit: usual.unit, unitDisplay: "short" })
    : "—";
  const state = w.stopping ? t("stopping") : t(`states.${w.state}`);
  return (
    <tr className="border-b border-line last:border-b-0">
      <td className="px-3 py-2">
        <span className="block sm:max-w-[320px]">
          <span className="flex items-center gap-2 font-medium text-ink">
            {what}
            {w.late && (
              <Tooltip label={t(w.state === "waiting" ? "lateWaiting" : "late")} multiline maw={260}>
                <span tabIndex={0} role="img" aria-label={t("lateShort")} className="flex text-warn">
                  <IconClockExclamation size={15} aria-hidden="true" />
                </span>
              </Tooltip>
            )}
          </span>
          <span className="block text-xs text-muted sm:hidden">
            {[w.person, state, since(w)].filter(Boolean).join(" · ")}
          </span>
        </span>
      </td>
      <td className={cell}>{w.person ?? t("theServer")}</td>
      <td className={cell}>
        <span className="flex items-center gap-2">
          <span
            aria-hidden="true"
            className="h-[7px] w-[7px] shrink-0 rounded-full"
            style={{ background: TONES[w.state] }}
          />
          {state}
        </span>
      </td>
      <td className={cell}>{since(w)}</td>
      <td className={cell}>{expected}</td>
      <td className={cell}>{t("attempts", { attempts: w.attempts, max: w.max_attempts })}</td>
      <td className="w-12 px-2 py-2 text-end">
        {w.state !== "failed" && (
          <DisabledReason reason={w.source === "manager" ? t("managerFinishes") : null}>
            <Tooltip label={t("stop")} disabled={w.source === "manager"}>
              <ActionIcon
                variant="subtle"
                color="red"
                aria-label={t("stopOf", { what })}
                data-does={t("stop")}
                loading={stopping}
                disabled={!w.can_stop}
                onClick={() => onStop(w)}
              >
                <IconPlayerStop size={16} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </DisabledReason>
        )}
      </td>
    </tr>
  );
}
