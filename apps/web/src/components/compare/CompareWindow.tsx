"use client";

import "./compare.css";
import { Button, Skeleton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { formatMoney } from "@bragnan/client/money";
import { groupModels, modelKey, MOST_COMPARED, type ChoosableModel } from "@bragnan/client/modelChoice";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { useBudgets, useModelChoice, useProviderName, useWholeQuestion } from "@/lib/api";
import { useCompare, useCompared, type ComparedAnswer } from "@/lib/compare";
import { useOffered } from "@/lib/access";
import { useModelEnds } from "@/lib/modelEnds";
import { isTerminal, useRunStream } from "@/lib/runStream";
import { useUi } from "@/lib/store";
import { useShowVersion } from "@/lib/versions";
import { AnswerBody, isAnswered } from "../answer/AnswerBody";
import { choicePlace } from "../composer/ModelPicker";
import { DisabledReason, InfoBadge } from "../Explain";
import { LargeWindow } from "../LargeWindow";
import { ListSkeleton, useNotify } from "../panels/ui";
import { ProviderMark } from "../ProviderMark";
import { MultiSelect } from "../Select";
import { useCurrentWorkspace } from "../WorkspaceIcon";

const OVER = ["succeeded", "failed", "cancelled"];
const LIVE = { kept: true, quiet: true };

/** The answers of several models to one message, side by side (ADR-0200): the conversation goes on from the one kept. */
export function CompareWindow({ runId, question }: { runId: string; question: string }) {
  const t = useTranslations("message.compare");
  const close = useUi((s) => s.closeCompare);
  const answers = useCompared(runId);
  const offered = useOffered("compare_models");
  const whole = useWholeQuestion(runId, question, true);
  return (
    <LargeWindow
      opened
      onClose={close}
      size={1180}
      title={<span className="text-[19px] font-semibold tracking-[-0.4px]">{t("title")}</span>}
    >
      <div className="flex flex-col gap-4" data-testid="compare-window">
        <p className="compare-question m-0" dir="auto">
          {whole}
        </p>
        {offered && answers.data && <Ask runId={runId} answers={answers.data} />}
        {answers.isPending ? (
          <ListSkeleton />
        ) : answers.isError ? (
          <Alert color="red">{t("notRead")}</Alert>
        ) : (
          <ul className="compare-answers" aria-label={t("title")}>
            {answers.data.map((a) => (
              <OneAnswer
                key={a.run_id}
                answer={a}
                here={a.run_id === runId}
                alone={answers.data.length === 1}
              />
            ))}
          </ul>
        )}
      </div>
    </LargeWindow>
  );
}

/** Which models answer it too. */
function Ask({ runId, answers }: { runId: string; answers: ComparedAnswer[] }) {
  const t = useTranslations("message.compare");
  const tm = useTranslations("modelChoice");
  const notify = useNotify();
  const name = useProviderName();
  const ends = useModelEnds();
  const place = choicePlace(useCurrentWorkspace());
  const choice = useModelChoice(place);
  const compare = useCompare(runId);
  const [picked, setPicked] = useState<string[]>([]);
  if (!choice.data) return null;
  if (!choice.data.allowed)
    return <Alert color="gray">{tm(choice.data.off_by === "workspace" ? "offHere" : "offInstance")}</Alert>;
  const label = (m: ChoosableModel) => name({ label: m.provider_label, kind: m.provider_kind });
  const working = answers.filter((a) => !OVER.includes(a.status)).length;
  const room = MOST_COMPARED - working;
  const chosen = choice.data.models.filter((m) => picked.includes(modelKey(m)));
  const reason = room <= 0 ? t("waiting") : chosen.length === 0 ? tm("pickFirst") : null;
  return (
    <div className="flex flex-col gap-2">
      <p className="m-0 text-sm text-muted">{t("about")}</p>
      <div className="flex flex-wrap items-end gap-2">
        <MultiSelect
          className="min-w-[240px] flex-1"
          label={t("models")}
          placeholder={t("pick")}
          maxValues={Math.max(room, 1)}
          value={picked}
          onChange={setPicked}
          data={groupModels(choice.data.models, label).map((g) => ({
            group: g.label,
            items: g.models.map((m) => ({
              value: modelKey(m),
              label: m.model,
              icon: <ProviderMark kind={g.kind} size={16} />,
              hint: ends(m.ends)?.text,
            })),
          }))}
        />
        <DisabledReason reason={reason}>
          <Button
            disabled={!!reason}
            loading={compare.isPending}
            onClick={() =>
              compare.mutate(
                {
                  models: chosen.map((m) => ({ provider_id: m.provider_id, model: m.model })),
                  workspace_id: place,
                },
                { onSuccess: () => setPicked([]), onError: notify.error },
              )
            }
          >
            {t("ask")}
          </Button>
        </DisabledReason>
      </div>
    </div>
  );
}

function OneAnswer({ answer: a, here, alone }: { answer: ComparedAnswer; here: boolean; alone: boolean }) {
  const tips = useTranslations("tips");
  const t = useTranslations("message.compare");
  const format = useFormatter();
  const currency = useBudgets().data?.currency;
  const view = useRunStream(a.run_id, LIVE);
  const show = useShowVersion();
  const over = isTerminal(view.phase) || OVER.includes(a.status);
  const phase = isTerminal(view.phase) ? view.phase : a.status;
  const answered = isAnswered(view);
  const tokens = a.tokens_in + a.tokens_out;
  const facts: [string, string][] = [
    ...(currency && a.spent_micros > 0
      ? [[t("cost"), formatMoney(format, a.spent_micros, currency)] as [string, string]]
      : []),
    [t("tokens"), format.number(tokens, { notation: "compact", maximumFractionDigits: 1 })],
    [
      t("time"),
      format.number(Math.max(1, Math.round(a.worked_ms / 1000)), { style: "unit", unit: "second" }),
    ],
  ];
  return (
    <li className="compare-answer" data-here={here || undefined} data-testid="compared-answer">
      <div className="flex items-start gap-2">
        {a.provider_kind && <ProviderMark kind={a.provider_kind} size={18} />}
        <h3 className="m-0 min-w-0 flex-1 text-sm font-semibold [overflow-wrap:anywhere]">
          {a.model ?? t("usual")}
        </h3>
        {here ? (
          <InfoBadge info={t("hereInfo")} variant="light" size="sm">
            {t("here")}
          </InfoBadge>
        ) : (
          !over && (
            <InfoBadge info={t("notYet")} variant="light" color="gray" size="sm">
              {t("writing")}
            </InfoBadge>
          )
        )}
      </div>
      <div className="compare-body">
        {answered ? (
          <AnswerBody
            runId={a.run_id}
            view={view}
            done={isTerminal(view.phase)}
            onAsk={() => undefined}
            asking
            over
          />
        ) : over && phase !== "succeeded" ? (
          <Alert color={phase === "failed" ? "red" : "gray"}>
            {t(phase === "failed" ? "failed" : "stopped")}
          </Alert>
        ) : (
          <div aria-hidden="true">
            <Skeleton height={12} radius="xl" />
            <Skeleton height={12} mt={10} radius="xl" />
            <Skeleton height={12} mt={10} width="62%" radius="xl" />
          </div>
        )}
      </div>
      {/* The words end a moment before the server has counted them. */}
      {OVER.includes(a.status) && (
        <dl className="compare-facts">
          {facts.map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
      )}
      {!alone && !here && (
        <DisabledReason
          info={tips("compareKeep")}
          reason={!over ? t("notYet") : phase === "succeeded" ? null : t("nothingToKeep")}
        >
          <Button
            size="compact-sm"
            variant="default"
            fullWidth
            loading={show.isPending}
            disabled={phase !== "succeeded"}
            onClick={() => show.mutate(a.run_id)}
          >
            {t("keep")}
          </Button>
        </DisabledReason>
      )}
    </li>
  );
}
