"use client";

import { Button, Loader, Progress } from "@mantine/core";
import {
  IconAlertTriangle,
  IconCheck,
  IconCircleDashed,
  IconPlayerPlay,
  IconPlugConnected,
  IconSparkles,
} from "@tabler/icons-react";
import {
  canBeLookedAt,
  canGoOn,
  isOfTheKey,
  ofTable,
  percentOf,
  reasonOf,
  stepsOf,
  waitOf,
  type DataCopy,
  type StepState,
} from "@bragnan/client/copies";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { Alert } from "@/components/Alert";
import { Explained } from "@/components/Explain";
import { confirmAction } from "@/lib/confirm";
import { useAskCopy, useCopies, useForgetCopy, useResumeCopy, useStopCopy } from "@/lib/copies";
import { useUi } from "@/lib/store";
import { useNotify } from "../ui";
import { NotKept } from "./NotKept";

/** The copy that fills this table from a connected service (ADR-0243). */
export function TableCopy({ table }: { table: string }) {
  const last = ofTable(useCopies().data, table);
  return last ? <CopyState of={last} /> : null;
}

const COLOR = { running: "accent", stuck: "orange", stopped: "gray", done: "teal" } as const;
type Status = keyof typeof COLOR;
const isStatus = (s: string): s is Status => s in COLOR;

const STEP: Record<StepState, ReactNode> = {
  done: <IconCheck size={14} className="text-[var(--mantine-color-teal-filled)]" aria-hidden="true" />,
  now: <Loader size={12} aria-hidden="true" />,
  wrong: (
    <IconAlertTriangle size={14} className="text-[var(--mantine-color-orange-filled)]" aria-hidden="true" />
  ),
  waits: <IconCircleDashed size={14} className="text-muted" aria-hidden="true" />,
};

/**
 * Where a copy is: its steps, how many rows, what it waits for, or why it is stuck and what can be done. On the card of an
 * import, `opens` gives the way to the table.
 */
export function CopyState({ of, opens = false }: { of: DataCopy; opens?: boolean }) {
  const t = useTranslations("copies");
  const locale = useLocale();
  const format = useFormatter();
  const notify = useNotify();
  const go = useUi((s) => s.go);
  const forget = useForgetCopy();
  const service = of.service;
  const status = isStatus(of.status) ? of.status : "stopped";
  const over = status === "done" || status === "stopped";
  const wait = waitOf(of);
  const percent = percentOf(of);
  const left = [
    of.skipped > 0 && t("skipped", { count: of.skipped }),
    of.emptied > 0 && t("emptied", { count: of.emptied }),
  ].filter((x): x is string => !!x);
  const table = of.table_id;
  return (
    <Alert
      color={wait ? "yellow" : status === "done" && left.length > 0 ? "orange" : COLOR[status]}
      title={t(status, { service })}
      withCloseButton={over}
      closeButtonLabel={t("forget")}
      onClose={() => forget.mutate(of.id, { onError: notify.error })}
      data-testid="copy-state"
    >
      <div className="flex flex-col items-start gap-3">
        {status !== "done" && <Steps of={of} />}
        {status !== "done" && percent !== null && (
          <Progress
            className="w-full"
            value={percent}
            color={status === "stuck" ? "orange" : undefined}
            animated={status === "running" && !wait}
            aria-label={t(status, { service })}
          />
        )}
        <p className="m-0" role="status">
          {of.copied === 0 && status === "running"
            ? t("starting")
            : of.total && status !== "done"
              ? t("progressOf", { copied: of.copied, total: Math.max(of.total, of.copied) })
              : t("progress", { copied: of.copied })}
        </p>
        {wait && (
          <p className="m-0">
            {t(`waits.${wait.why}`, {
              service,
              time: format.dateTime(new Date(wait.until), {
                weekday: "long",
                hour: "2-digit",
                minute: "2-digit",
              }),
            })}
          </p>
        )}
        {status === "running" && !wait && <p className="m-0 text-xs text-muted">{t("background")}</p>}
        {status === "stuck" && (
          <>
            <p className="m-0">{t(`reasons.${reasonOf(of)}`, { service })}</p>
            {of.error_said && (
              <p className="m-0 text-xs text-muted [overflow-wrap:anywhere]">
                {t("said", { service, words: of.error_said })}
              </p>
            )}
          </>
        )}
        {(status === "stuck" || status === "stopped") && (
          <p className="m-0">{t("safe", { copied: of.copied })}</p>
        )}
        {left.length > 0 && (
          <p className="m-0">{new Intl.ListFormat(locale, { type: "unit" }).format(left)}</p>
        )}
        <NotKept of={of} />
        <Actions of={of}>
          {opens && table && of.copied > 0 && (
            <Button size="compact-sm" variant="default" onClick={() => go({ panel: "tables", table })}>
              {t("open")}
            </Button>
          )}
        </Actions>
      </div>
    </Alert>
  );
}

function Steps({ of }: { of: DataCopy }) {
  const t = useTranslations("copies.steps");
  return (
    <ol aria-label={t("title")} className="m-0 flex list-none flex-wrap gap-x-4 gap-y-1 p-0 text-xs">
      {stepsOf(of).map(({ step, state }) => (
        <li
          key={step}
          aria-current={state === "now" ? "step" : undefined}
          className={`flex items-center gap-1.5 ${state === "waits" ? "text-muted" : ""}`}
        >
          {STEP[state]}
          {t(step)}
          <span className="sr-only">{t(`states.${state}`)}</span>
        </li>
      ))}
    </ol>
  );
}

/** What helps with one in this state, and nothing else. */
function Actions({ of, children }: { of: DataCopy; children: ReactNode }) {
  const t = useTranslations("copies");
  const notify = useNotify();
  const stop = useStopCopy();
  const resume = useResumeCopy();
  const ask = useAskCopy();
  const openRequest = useUi((s) => s.openRequest);
  const openSettings = useUi((s) => s.openSettings);
  const service = of.service;
  const goes = canGoOn(of) || !!waitOf(of);
  const looked = canBeLookedAt(of);
  const connection = of.status === "stuck" && isOfTheKey(of);
  const onStop = async () => {
    const yes = await confirmAction({
      message: t("stopConfirm", { service, copied: of.copied }),
      confirmLabel: t("stop"),
      // It can go on later.
      danger: false,
    });
    if (yes) stop.mutate(of.id, { onError: notify.error });
  };
  const onAsk = () => {
    const text = t("askRequest", { service, table: of.table_name ?? "" });
    ask.mutate(
      { id: of.id, text },
      {
        onSuccess: ({ run }) =>
          openRequest({ id: run.id, question: text, conversationId: run.conversation_id }),
        onError: notify.error,
      },
    );
  };
  return (
    <div className="flex flex-wrap gap-2 empty:hidden">
      {connection && (
        <Explained info={t("openApisInfo")}>
          <Button
            size="compact-sm"
            leftSection={<IconPlugConnected size={14} aria-hidden="true" />}
            onClick={() => openSettings("apis")}
          >
            {t("openApis")}
          </Button>
        </Explained>
      )}
      {looked && (
        <Explained info={t("askInfo")}>
          <Button
            size="compact-sm"
            leftSection={<IconSparkles size={14} aria-hidden="true" />}
            loading={ask.isPending}
            onClick={onAsk}
          >
            {t("ask")}
          </Button>
        </Explained>
      )}
      {goes && (
        <Explained info={t("resumeInfo")}>
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconPlayerPlay size={14} aria-hidden="true" />}
            loading={resume.isPending}
            onClick={() => resume.mutate(of.id, { onError: notify.error })}
          >
            {t("resume")}
          </Button>
        </Explained>
      )}
      {children}
      {of.status === "running" && (
        <Button size="compact-sm" variant="default" loading={stop.isPending} onClick={() => void onStop()}>
          {t("stop")}
        </Button>
      )}
    </div>
  );
}
