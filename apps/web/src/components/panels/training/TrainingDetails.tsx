"use client";

import { Button, Progress, Table, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconArrowLeft, IconDownload, IconFile, IconPlayerStop } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { SubmitButton } from "@/components/Explain";
import {
  fileContentUrl,
  type TrainingDetail,
  type TrainingPrediction,
  type TrainingReport,
  useAskTrainedModel,
  useDeleteTraining,
  useRenameTraining,
  useStopTraining,
  useTraining,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { isWorking } from "@/lib/training";
import { useSure } from "@/lib/useSure";
import { State } from "../TrainingSettings";
import { Card, Empty, PanelSkeleton, useNotify } from "../ui";
import { DeleteCard, RenameCard } from "./OneCards";
import { TableSelect, useReason } from "./NewTraining";
import { Report } from "./Report";

/** One training: how it goes, what the model is worth, and what to ask it. */
export function TrainingDetails({ id, onBack }: { id: string; onBack: () => void }) {
  const t = useTranslations("training");
  const tc = useTranslations();
  const one = useTraining(id);
  return (
    <div className="flex flex-col gap-4">
      <Button
        variant="subtle"
        size="compact-sm"
        className="self-start"
        leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
        onClick={onBack}
      >
        {t("all")}
      </Button>
      {one.isPending ? (
        <PanelSkeleton />
      ) : one.isError ? (
        <Alert color="red">{errorMessage(one.error, tc)}</Alert>
      ) : (
        <Details key={id} training={one.data} onDeleted={onBack} />
      )}
    </div>
  );
}

function Details({ training: x, onDeleted }: { training: TrainingDetail; onDeleted: () => void }) {
  const t = useTranslations("training");
  const notify = useNotify();
  const openFile = useUi((s) => s.openFile);
  const sure = useSure();
  const stop = useStopTraining();
  const rename = useRenameTraining();
  const remove = useDeleteTraining();
  const working = isWorking(x);

  return (
    <>
      <Card
        id="training-one"
        title={x.name}
        intro={t("foresees", { target: x.job.target, file: x.file_name })}
        actions={
          <>
            <State training={x} />
            {working && (
              <Button
                size="compact-sm"
                variant="default"
                loading={stop.isPending}
                leftSection={<IconPlayerStop size={14} aria-hidden="true" />}
                onClick={() =>
                  void sure("training", { name: x.name }, () => stop.mutate(x.id, { onError: notify.error }))
                }
              >
                {t("stop")}
              </Button>
            )}
          </>
        }
      >
        {working && (
          <div role="status">
            <Progress
              animated
              value={x.parts ? Math.max(4, (100 * x.part) / x.parts) : 4}
              aria-hidden="true"
            />
            <p className="m-0 mt-2 text-xs text-muted">
              {x.parts ? t("step", { part: x.part, parts: x.parts }) : t("statusInfo.queued")} {t("leave")}
            </p>
          </div>
        )}
        {x.status === "failed" && (
          <Alert color="red" title={t("status.failed")}>
            <span className="text-xs">
              {x.error && t.has(`reasons.${x.error}`) ? t(`reasons.${x.error}`) : t("reasons.crashed")}
            </span>
          </Alert>
        )}
        {x.status === "stopped" && <Empty>{t("statusInfo.stopped")}</Empty>}
        {x.status === "ready" &&
          (x.model_file_id ? (
            <div className="flex flex-wrap items-center gap-2">
              <Button
                size="compact-sm"
                variant="default"
                leftSection={<IconFile size={14} aria-hidden="true" />}
                onClick={() => openFile(x.model_file_id!)}
              >
                {t("openModel")}
              </Button>
              <Button
                component="a"
                href={fileContentUrl(x.model_file_id, { download: true })}
                size="compact-sm"
                variant="default"
                leftSection={<IconDownload size={14} aria-hidden="true" />}
              >
                {t("download")}
              </Button>
              <span className="text-xs text-muted">{t("onnx")}</span>
            </div>
          ) : (
            <Alert color="yellow">
              <span className="text-xs">{t("reasons.model_gone")}</span>
            </Alert>
          ))}
      </Card>

      {x.report && x.model_file_id && <Use training={x} report={x.report} />}
      {x.report && <Report job={x.job} report={x.report} />}

      <RenameCard
        id="training-rename"
        name={x.name}
        loading={rename.isPending}
        onRename={(name, then) => rename.mutate({ id: x.id, name }, then)}
      />
      <DeleteCard
        id="training-delete"
        title={t("delete.title")}
        intro={t("delete.intro")}
        confirm={t("delete.confirm", { name: x.name })}
        label={t("delete.do")}
        loading={remove.isPending}
        onDelete={(then) => remove.mutate(x.id, { ...then, onSuccess: onDeleted })}
      />
    </>
  );
}

/** Asking the model: a few values typed here, or a whole table. */
function Use({ training: x, report }: { training: TrainingDetail; report: TrainingReport }) {
  const t = useTranslations("training");
  const reason = useReason();
  const typed = useAskTrainedModel();
  const table = useAskTrainedModel();
  const [values, setValues] = useState<Record<string, string>>({});
  const [file, setFile] = useState<string | null>(null);
  // What counts most comes first; the others stay available, one click away.
  const order = new Map(report.matters.map((m, i) => [m.name, i]));
  const columns = [...report.columns].sort(
    (a, b) => (order.get(a.name) ?? Infinity) - (order.get(b.name) ?? Infinity) || 0,
  );
  const [all, setAll] = useState(false);
  const shown = all ? columns : columns.slice(0, 8);
  const filled = Object.fromEntries(Object.entries(values).filter(([, v]) => v.trim()));

  return (
    <Card id="training-use" title={t("use.title")} intro={t("use.intro")}>
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          typed.mutate({ id: x.id, rows: [filled] });
        }}
      >
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          {shown.map((c) => (
            <TextInput
              key={c.name}
              label={c.name}
              placeholder={t(`kinds.${c.kind === "number" || c.kind === "date" ? c.kind : "category"}`)}
              maxLength={2000}
              inputMode={c.kind === "number" ? "decimal" : undefined}
              value={values[c.name] ?? ""}
              onChange={(e) => {
                const value = e.currentTarget.value;
                setValues((v) => ({ ...v, [c.name]: value }));
              }}
            />
          ))}
        </div>
        {!all && columns.length > shown.length && (
          <Button variant="subtle" size="compact-sm" className="self-start" onClick={() => setAll(true)}>
            {t("use.more", { count: columns.length - shown.length })}
          </Button>
        )}
        {typed.isError && <Alert color="red">{reason(typed.error)}</Alert>}
        <div className="self-start">
          <SubmitButton
            loading={typed.isPending}
            disabled={Object.keys(filled).length === 0}
            reason={t("use.needsValue")}
          >
            {t("use.ask")}
          </SubmitButton>
        </div>
      </form>

      <form
        className="flex flex-col gap-3 border-t border-line pt-4"
        onSubmit={(e) => {
          e.preventDefault();
          if (file) table.mutate({ id: x.id, file_id: file }, { onSuccess: () => setFile(null) });
        }}
      >
        <TableSelect
          label={t("use.table")}
          description={t("use.tableHelp")}
          value={file}
          onChange={setFile}
        />
        {table.isError && <Alert color="red">{reason(table.error)}</Alert>}
        <div className="self-start">
          <SubmitButton
            variant="default"
            loading={table.isPending}
            disabled={!file}
            reason={t("use.needsTable")}
          >
            {t("use.askTable")}
          </SubmitButton>
        </div>
      </form>

      {x.predictions.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("use.answers")}>
          {x.predictions.map((p) => (
            <Answer key={p.id} prediction={p} />
          ))}
        </ul>
      )}
    </Card>
  );
}

function Answer({ prediction: p }: { prediction: TrainingPrediction }) {
  const t = useTranslations("training");
  const when = useRelativeTime();
  const format = useFormatter();
  const openFile = useUi((s) => s.openFile);
  const r = p.result;
  const write = (v: unknown) =>
    typeof v === "number"
      ? format.number(v, { maximumSignificantDigits: 5 })
      : v === null || v === undefined
        ? "–"
        : String(v);
  const names = r?.first[0] ? Object.keys(r.first[0]) : [];
  return (
    <li className="flex flex-col gap-2 rounded-xl border border-line px-3 py-2">
      <span className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted">
        <span className="min-w-0 truncate">
          {p.file_name ?? t("use.typed")} · {when(p.created_at)}
        </span>
        {p.result_file_id && (
          <Button size="compact-xs" variant="default" onClick={() => openFile(p.result_file_id!)}>
            {t("use.openResult")}
          </Button>
        )}
      </span>
      {p.status === "queued" && (
        <Progress size="sm" animated value={100} aria-label={t("use.working")} role="status" />
      )}
      {p.status === "failed" && (
        <p className="m-0 text-xs" style={{ color: "var(--danger)" }}>
          {p.error && t.has(`reasons.${p.error}`) ? t(`reasons.${p.error}`) : t("reasons.crashed")}
        </p>
      )}
      {r && (
        <>
          {r.missing.length > 0 && (
            <p className="m-0 text-xs text-muted">{t("use.missing", { names: format.list(r.missing) })}</p>
          )}
          <div className="overflow-x-auto">
            <Table className="text-xs" withRowBorders>
              <Table.Thead>
                <Table.Tr>
                  {/* What the model said comes first: a wide table hides its last columns. */}
                  {[...names].reverse().map((n) => (
                    <Table.Th key={n}>{n}</Table.Th>
                  ))}
                </Table.Tr>
              </Table.Thead>
              <Table.Tbody>
                {r.first.slice(0, 5).map((row, i) => (
                  <Table.Tr key={i}>
                    {[...names].reverse().map((n) => (
                      <Table.Td key={n} className={n === r.column ? "font-semibold" : undefined}>
                        {write(row[n])}
                      </Table.Td>
                    ))}
                  </Table.Tr>
                ))}
              </Table.Tbody>
            </Table>
          </div>
          {r.rows > 5 && <p className="m-0 text-xs text-muted">{t("use.rows", { count: r.rows })}</p>}
        </>
      )}
    </li>
  );
}
