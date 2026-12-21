"use client";

import { ActionIcon, Button, SegmentedControl, Tooltip } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import {
  IconArrowsMaximize,
  IconBrowser,
  IconPlayerPause,
  IconPlayerPlay,
  IconRefresh,
  IconRoute,
  IconShieldQuestion,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useState, type ReactNode } from "react";
import { useClearModelChoice, useDecideApproval, useModelChoice, usePauseRun, useResumeRun } from "@/lib/api";
import { useGuide } from "@/lib/guide";
import { CHOICE_RUN_ERRORS } from "@/lib/modelChoice";
import { currentStage, doing, type Stage } from "@/lib/runSteps";
import { isTerminal, type ModelTrouble, type PendingApproval, type RunView } from "@/lib/runStream";
import { useUi } from "@/lib/store";
import { useToolTitle } from "@/lib/tools";
import { choicePlace } from "../composer/ModelPicker";
import { InfoBadge } from "../Explain";
import { useNotify } from "../panels/ui";
import { useCurrentWorkspace } from "../WorkspaceIcon";

/**
 * What the sphere says of the request on screen, in a few words: what it is doing now, what it
 * needs from the person with the buttons to answer, what went wrong and what to do about it. The
 * rest is one button away ("See everything").
 */
export function RunSpeech({
  view,
  stages,
  runId,
  inline,
  onOpen,
  onLive,
  onRetry,
  asking,
}: {
  view: RunView;
  stages: readonly Stage[];
  runId: string;
  /** In the page, under the sphere: on a narrow screen, where beside it there is no room. */
  inline: boolean;
  onOpen: () => void;
  onLive: (reason?: string) => void;
  /** Asks the same thing again. */
  onRetry: () => void;
  /** A request is being sent. */
  asking: boolean;
}) {
  const t = useTranslations("run");
  const label = useTranslations("presence.speech")("label");
  const pending = view.approvals.filter((a) => a.status === "pending");
  const approval = pending[0];
  const tone =
    view.phase === "failed"
      ? "danger"
      : approval || view.phase === "paused" || view.phase === "waiting_user" || view.trouble
        ? "warn"
        : "accent";
  return (
    <div
      role="status"
      aria-live="polite"
      aria-label={label}
      className="speech"
      data-tone={tone}
      data-tall={approval ? "" : undefined}
      data-inline={inline || undefined}
      data-testid="run-speech"
    >
      {approval ? (
        <Approval
          key={approval.id}
          approval={approval}
          onLive={approval.tool === "browser_handover" ? () => onLive(approval.summary) : undefined}
        >
          <SeeAll onOpen={onOpen} />
          {pending.length > 1 && (
            <span className="text-[11px] text-muted">{t("say.more", { count: pending.length - 1 })}</span>
          )}
        </Approval>
      ) : (
        <Now view={view} stages={stages} runId={runId} onLive={onLive} onRetry={onRetry} asking={asking}>
          <SeeAll onOpen={onOpen} />
        </Now>
      )}
    </div>
  );
}

function SeeAll({ onOpen }: { onOpen: () => void }) {
  const t = useTranslations("run.say");
  return (
    <Tooltip label={t("all")}>
      <ActionIcon variant="subtle" color="gray" radius="xl" aria-label={t("all")} onClick={onOpen}>
        <IconArrowsMaximize size={16} aria-hidden="true" />
      </ActionIcon>
    </Tooltip>
  );
}

/** What is done about a model that does not answer: the wait, then the new attempt, or another model. */
function useTrouble(trouble: ModelTrouble | null): string | null {
  const t = useTranslations("run");
  // The attempt whose wait is over: it is being made.
  const [made, setMade] = useState<ModelTrouble | null>(null);
  useEffect(() => {
    if (trouble?.kind !== "retry") return;
    const wait = setTimeout(() => setMade(trouble), trouble.wait);
    return () => clearTimeout(wait);
  }, [trouble]);
  if (!trouble) return null;
  if (trouble.kind === "fallback")
    return t("fallback", { from: trouble.fromModel, to: trouble.toModel, provider: trouble.toProvider });
  const { model, attempt, attempts } = trouble;
  return made === trouble
    ? t("retryingNow", { model, attempt, attempts })
    : t("retrying", { model, attempt, attempts, seconds: Math.max(1, Math.round(trouble.wait / 1000)) });
}

/** One sentence on where it is, and what can be done about it. */
function Now({
  view,
  stages,
  runId,
  onLive,
  onRetry,
  asking,
  children,
}: {
  view: RunView;
  stages: readonly Stage[];
  runId: string;
  onLive: (reason?: string) => void;
  onRetry: () => void;
  asking: boolean;
  children: ReactNode;
}) {
  const t = useTranslations("run");
  const title = useToolTitle();
  const notify = useNotify();
  const pause = usePauseRun();
  const resume = useResumeRun();
  const startGuide = useGuide((s) => s.start);
  const { phase, guide } = view;
  const done = isTerminal(phase);
  const trouble = useTrouble(done ? null : view.trouble);
  const action = doing(view.steps);
  const at = stages[currentStage(stages)]?.from;
  const spent = view.budgets.at(-1);
  const actions = view.steps.filter((s) => s.tool !== "update_plan").length;

  let text: string;
  if (phase === "failed") text = t("failed");
  else if (phase === "cancelled") text = t("stopped");
  else if (phase === "paused" && view.stopped?.limit) text = t("atLimit.paused");
  else if (phase === "paused") text = t("paused");
  else if (spent)
    text = t(spent.level === "exceeded" ? "budgetExceeded" : "budgetAlert", {
      scope: t(`budgetScope.${spent.scope}`),
      period: t(`budgetPeriod.${spent.period}`),
    });
  else if (done && view.stopped?.reason) text = t(`stoppedAt.${view.stopped.reason}`);
  else if (done) text = actions > 0 ? t("say.done", { count: actions }) : t("success");
  else if (view.concluding) text = t("say.concluding");
  else if (view.pauseRequested) text = t("pauseRequested");
  else if (trouble) text = trouble;
  else if (phase === "queued") text = t("say.queued");
  else if (action) text = t("say.doing", { what: title(action.tool, action.title) });
  else if (view.text) text = t("say.answering");
  else if (at?.kind === "plan") text = t("say.doing", { what: at.title });
  else text = t("thinking");

  const canPause = (phase === "running" || phase === "queued") && !view.pauseRequested;
  // Its browser can be watched while it works; afterwards, from the details.
  const browsing = !done && view.steps.some((s) => s.tool?.startsWith("browser_"));
  const buttons = (
    <>
      {/* At a limit, the panel under the steps says how to go on. */}
      {phase === "paused" && !view.stopped?.limit && (
        <Button
          size="compact-sm"
          radius="xl"
          variant="light"
          color="yellow"
          leftSection={<IconPlayerPlay size={14} aria-hidden="true" />}
          loading={resume.isPending}
          onClick={() => resume.mutate(runId, { onError: notify.error })}
        >
          {t("resume")}
        </Button>
      )}
      {browsing && (
        <Button
          size="compact-sm"
          radius="xl"
          variant="light"
          leftSection={<IconBrowser size={14} aria-hidden="true" />}
          onClick={() => onLive()}
        >
          {t("live.open")}
        </Button>
      )}
      {done && guide && (
        <Button
          size="compact-sm"
          radius="xl"
          variant="light"
          leftSection={<IconRoute size={14} aria-hidden="true" />}
          onClick={() => startGuide(guide.steps)}
        >
          {t("showMe")}
        </Button>
      )}
    </>
  );
  const hasButtons = (phase === "paused" && !view.stopped?.limit) || browsing || (done && guide !== null);
  return (
    <>
      <div className="flex items-center gap-2">
        <p
          className="m-0 line-clamp-3 min-w-0 flex-1 text-start text-[13.5px] leading-snug"
          data-testid="run-now"
        >
          {text}
        </p>
        {canPause && (
          <Tooltip label={t("pause")}>
            <ActionIcon
              variant="subtle"
              color="gray"
              radius="xl"
              aria-label={t("pause")}
              loading={pause.isPending}
              onClick={() => pause.mutate(runId, { onError: notify.error })}
            >
              <IconPlayerPause size={16} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        )}
        {children}
      </div>
      {phase === "failed" && <Failure error={view.error} onRetry={onRetry} asking={asking} />}
      {hasButtons && <div className="mt-2.5 flex flex-wrap items-center gap-2">{buttons}</div>}
    </>
  );
}

/** Why it could not answer, with what puts it right when Bragnan knows. */
function Failure({
  error,
  onRetry,
  asking,
}: {
  error: RunView["error"];
  onRetry: () => void;
  asking: boolean;
}) {
  const t = useTranslations("run");
  const tc = useTranslations("common");
  const notify = useNotify();
  const openSettings = useUi((s) => s.openSettings);
  const setModelPicker = useUi((s) => s.setModelPicker);
  const nextModel = useUi((s) => s.nextModel);
  const setNextModel = useUi((s) => s.setNextModel);
  const needsModels =
    error !== null && ["no_model_provider", "no_model_selected", "no_local_model"].includes(error.code);
  // A chosen model could not be used: choose another, or go back to the settings.
  const choiceFailed = error !== null && (CHOICE_RUN_ERRORS as readonly string[]).includes(error.code);
  // The model answered nothing after every attempt: the same again later, or another model now.
  const modelFailed = error !== null && error.code.startsWith("provider_");
  const choice = useModelChoice(choicePlace(useCurrentWorkspace()), choiceFailed || modelFailed);
  const canChoose = choiceFailed || (modelFailed && choice.data?.allowed === true);
  const clearChoice = useClearModelChoice();
  const canReset = choiceFailed && (nextModel !== null || (choice.data?.kept ?? null) !== null);
  if (!error) return null;
  return (
    <div role="alert" className="mt-1 text-start">
      <p className="m-0 text-xs text-muted [overflow-wrap:anywhere]">
        {choiceFailed ? t(`errors.${error.code}`) : error.message}
      </p>
      <div className="mt-2.5 flex flex-wrap gap-2">
        {needsModels ? (
          <Button size="compact-sm" radius="xl" variant="light" onClick={() => openSettings("models")}>
            {t("openModels")}
          </Button>
        ) : (
          <Button
            size="compact-sm"
            radius="xl"
            variant="light"
            leftSection={<IconRefresh size={14} aria-hidden="true" />}
            loading={asking}
            onClick={onRetry}
          >
            {tc("retry")}
          </Button>
        )}
        {canChoose && (
          <Button size="compact-sm" radius="xl" variant="light" onClick={() => setModelPicker(true)}>
            {t("chooseModel")}
          </Button>
        )}
        {canReset && (
          <Button
            size="compact-sm"
            radius="xl"
            variant="subtle"
            loading={clearChoice.isPending}
            onClick={() => {
              setNextModel(null);
              if (choice.data?.kept)
                clearChoice.mutate(undefined, {
                  onSuccess: () => notifications.show({ message: t("settingsBack"), color: "accent" }),
                  onError: notify.error,
                });
            }}
          >
            {t("useSettings")}
          </Button>
        )}
      </div>
    </div>
  );
}

/** An action that waits for the person: what it is, how risky, and the answer. */
function Approval({
  approval,
  onLive,
  children,
}: {
  approval: PendingApproval;
  onLive?: () => void;
  children: ReactNode;
}) {
  const t = useTranslations("run.approval");
  // The assistant handed the browser over: the answer is "done" or "stop".
  const handover = onLive !== undefined;
  const notify = useNotify();
  const decide = useDecideApproval();
  const title = useToolTitle();
  const [remember, setRemember] = useState<"once" | "site" | "day" | "always">("once");
  const answer = (approve: boolean) =>
    decide.mutate(
      { id: approval.id, approve, remember: approve ? remember : "once" },
      { onError: notify.error },
    );
  return (
    <div
      role="group"
      aria-labelledby={`approval-${approval.id}`}
      className="flex flex-col gap-2.5 text-start"
      data-testid="approval-card"
    >
      <div className="flex items-center gap-2">
        <IconShieldQuestion size={18} className="shrink-0 text-warn" aria-hidden="true" />
        <p id={`approval-${approval.id}`} className="m-0 flex-1 text-sm font-medium">
          {handover ? t("handover.title") : t("title", { action: title(approval.tool, approval.title) })}
        </p>
        <InfoBadge
          info={t(`riskInfo.${approval.risk}`)}
          size="xs"
          variant="light"
          color={approval.risk === "critical" ? "red" : "yellow"}
        >
          {t(`risk.${approval.risk}`)}
        </InfoBadge>
      </div>
      <p
        // Scrolls when it is long: with the keyboard too.
        tabIndex={0}
        className="m-0 max-h-[84px] overflow-y-auto whitespace-pre-wrap break-words text-xs text-muted"
      >
        {approval.summary}
      </p>
      {approval.reason && (
        <p className="m-0 text-[11px] text-muted" data-testid="approval-outside-content">
          {t(approval.reason === "unknown_address" ? "unknownAddress" : "outsideContent")}
        </p>
      )}
      {handover && (
        <div className="flex flex-wrap items-center gap-2">
          <Button size="compact-sm" leftSection={<IconBrowser size={16} />} onClick={onLive}>
            {t("handover.open")}
          </Button>
          <p className="m-0 text-[11px] text-muted">{t("handover.hint")}</p>
        </div>
      )}
      {approval.canRemember || approval.site ? (
        <SegmentedControl
          size="xs"
          value={remember}
          onChange={(v) => setRemember(v as typeof remember)}
          aria-label={t("remember")}
          data={
            approval.site
              ? [
                  { value: "once", label: t("once") },
                  { value: "site", label: t("site", { site: approval.site }) },
                ]
              : [
                  { value: "once", label: t("once") },
                  { value: "day", label: t("day") },
                  { value: "always", label: t("always") },
                ]
          }
        />
      ) : (
        approval.risk === "critical" && <p className="m-0 text-[11px] text-muted">{t("everyTime")}</p>
      )}
      <div className="flex items-center gap-2">
        {children}
        <span className="flex-1" />
        <Button
          size="compact-sm"
          radius="xl"
          variant="default"
          disabled={decide.isPending}
          onClick={() => answer(false)}
        >
          {handover ? t("handover.stop") : t("deny")}
        </Button>
        <Button size="compact-sm" radius="xl" loading={decide.isPending} onClick={() => answer(true)}>
          {handover ? t("handover.done") : t("approve")}
        </Button>
      </div>
    </div>
  );
}
