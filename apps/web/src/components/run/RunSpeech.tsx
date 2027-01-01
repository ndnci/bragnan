"use client";

import { ActionIcon, Anchor, Button, Tooltip, UnstyledButton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { notifications } from "@mantine/notifications";
import { modelFailure, providerSaid } from "@bragnan/client/modelTrouble";
import {
  IconBrowser,
  IconDeviceDesktop,
  IconPlayerPause,
  IconPlayerPlay,
  IconRefresh,
  IconRoute,
} from "@tabler/icons-react";
import { waitsWords } from "@bragnan/client/urgent";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import {
  useClearModelChoice,
  useModelChoice,
  usePauseRun,
  useResumeRun,
  useRunBrowser,
  useRunLimits,
} from "@/lib/api";
import { useGuide } from "@/lib/guide";
import { CHOICE_RUN_ERRORS } from "@/lib/modelChoice";
import { currentStage, doing, lookedAtScreen, type Stage } from "@/lib/runSteps";
import { useRoomAbove } from "@/lib/roomAbove";
import { isTerminal, type ModelTrouble, type RunView } from "@/lib/runStream";
import { useUi } from "@/lib/store";
import { useToolTitle } from "@/lib/tools";
import { choicePlace } from "../composer/ModelPicker";
import { BlockedNote } from "./BlockedNote";
import { OriginalError } from "./ModelTrouble";
import { SlowNote } from "./SlowNote";
import { useNotify } from "../panels/ui";
import { useCurrentWorkspace } from "../WorkspaceIcon";
import { ApprovalCard } from "./ApprovalCard";
import { seeAtLimit } from "./RequestLimits";
import { TopicNote } from "./TopicNote";
import { Explained } from "../Explain";

/** The bubble is narrow, and some languages are long: a button shows its whole text, on two lines if it must. */
const WRAPS = {
  className: "h-auto max-w-full py-1",
  styles: { label: { whiteSpace: "normal", lineHeight: 1.25, textAlign: "start" } },
} as const;

/**
 * What the sphere says of the request on screen, in a few words: what it is doing now, what it
 * needs from the person with the buttons to answer, what went wrong and what to do about it. All of
 * the request opens from its steps and from its answer, not from here.
 */
export function RunSpeech({
  view,
  stages,
  runId,
  inline,
  aside,
  bare = false,
  onLive,
  onScreen,
  onRetry,
  asking,
}: {
  view: RunView;
  stages: readonly Stage[];
  runId: string;
  /** One line beside the small sphere, on a phone where the answer is read: only what needs more is in the page. */
  aside: boolean;
  /** In the page, under the sphere: on a narrow screen, where beside it there is no room. */
  inline: boolean;
  /** No sphere is near to say it: a line of the page, or a card without an arrow when it needs the person. */
  bare?: boolean;
  onLive: () => void;
  /** Shows what it saw of the person's own screen. */
  onScreen: () => void;
  /** Asks the same thing again. */
  onRetry: () => void;
  /** A request is being sent. */
  asking: boolean;
}) {
  const t = useTranslations("run");
  const label = useTranslations("presence.speech")("label");
  const waiting = useTranslations("inbox")("approvalsTitle");
  const pending = view.approvals.filter((a) => a.status === "pending");
  const approval = pending[0];
  const setAwaits = useUi((s) => s.setAwaits);
  const awaits = !!approval;
  useEffect(() => {
    if (!awaits) return;
    setAwaits(runId);
    return () => setAwaits(null);
  }, [awaits, runId, setAwaits]);
  // Those asked at the same time make one question.
  const others = pending.slice(1).filter((a) => a.batchId === approval?.batchId);
  const later = pending.length - 1 - others.length;
  const tone =
    view.phase === "failed"
      ? "danger"
      : approval || view.phase === "paused" || view.phase === "waiting_user" || view.trouble
        ? "warn"
        : "accent";
  const wide = !approval && view.phase === "failed";
  // A question grows upwards beside the sphere: a long one stops under the header, and scrolls. What went wrong,
  // with a note on its topic, is tall too: it starts lower then.
  const room = useRoomAbove<HTMLDivElement>((!!approval || wide) && !inline && !aside && !bare);
  if (aside && !approval)
    return (
      <div
        role="status"
        aria-live="polite"
        aria-label={label}
        className="speech-low"
        data-tone={tone}
        data-testid="run-speech"
      >
        <Now
          view={view}
          stages={stages}
          runId={runId}
          onLive={onLive}
          onScreen={onScreen}
          onRetry={onRetry}
          asking={asking}
          line="speech-line"
        />
      </div>
    );
  return (
    <>
      {/* The question itself is read aloud from its card. */}
      {aside && (
        <p aria-hidden="true" className="speech-line m-0 flex items-center text-start">
          <span className="speech-words">{waiting}</span>
        </p>
      )}
      <div
        ref={room}
        role="status"
        aria-live="polite"
        aria-label={label}
        className={approval ? "speech speech-asks" : "speech"}
        data-apart={aside || bare || undefined}
        data-plain={(bare && tone === "accent") || undefined}
        data-tone={tone}
        data-tall={approval ? "" : undefined}
        data-wide={wide ? "" : undefined}
        data-inline={inline || undefined}
        data-testid="run-speech"
      >
        {approval ? (
          <ApprovalCard
            key={approval.batchId}
            asked={[approval, ...others]}
            runId={runId}
            waits={view.phase === "waiting_user"}
            onLive={approval.tool === "browser_handover" ? onLive : undefined}
          >
            <InYourWords />
            {later > 0 && <span className="text-[11px] text-muted">{t("say.more", { count: later })}</span>}
          </ApprovalCard>
        ) : (
          <>
            <Now
              view={view}
              stages={stages}
              runId={runId}
              onLive={onLive}
              onScreen={onScreen}
              onRetry={onRetry}
              asking={asking}
            />
            {view.context && (
              <TopicNote key={`${runId}-${view.context.id}`} filed={view.context} runId={runId} />
            )}
          </>
        )}
      </div>
    </>
  );
}

/** Leads to the field, where what is written answers instead of the buttons. */
function InYourWords() {
  const t = useTranslations("run.approval");
  return (
    // Under it: what is asked, above, stays in sight.
    <Tooltip
      label={t("inWordsAbout")}
      position="bottom"
      multiline
      maw={280}
      events={{ hover: true, focus: true, touch: true }}
    >
      <Anchor
        component="button"
        type="button"
        size="11px"
        onClick={() => document.querySelector<HTMLElement>("[data-composer]")?.focus()}
      >
        {t("inWords")}
      </Anchor>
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
  onScreen,
  onRetry,
  asking,
  line = "",
}: {
  view: RunView;
  stages: readonly Stage[];
  runId: string;
  onLive: () => void;
  /** Shows what it saw of the person's own screen. */
  onScreen: () => void;
  onRetry: () => void;
  asking: boolean;
  /** The class of the line with the sentence, when it has a place of its own. */
  line?: string;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("run");
  const see = useTranslations("presence.speech");
  const title = useToolTitle();
  const notify = useNotify();
  const tm = useTranslations("message.again");
  const pause = usePauseRun();
  const resume = useResumeRun();
  const startGuide = useGuide((s) => s.start);
  const { phase, guide } = view;
  const done = isTerminal(phase);
  const trouble = useTrouble(done ? null : view.trouble);
  const action = doing(view.steps);
  // A step that waits for a place says for what, and since when (ADR-0142).
  const held = done ? undefined : view.steps.findLast((s) => s.status === "running" && s.blocked);
  const waits = useRunLimits(runId, true, phase === "queued").data?.waits;
  const at = stages[currentStage(stages)]?.from;
  const spent = view.budgets.at(-1);
  const actions = view.steps.filter((s) => s.tool !== "update_plan").length;

  const atLimit = phase === "paused" && !!view.stopped?.limit;

  let text: string;
  if (phase === "failed") text = t("failed");
  else if (phase === "cancelled") text = t("stopped");
  // Beside the small sphere there is room for a few words.
  else if (atLimit) text = t(line ? "atLimit.label" : "atLimit.paused");
  else if (view.givesWay) {
    const { key, request } = waitsWords(view.givesWay);
    text = t(key, { request });
  } else if (phase === "paused") text = t("paused");
  else if (spent)
    text = t(spent.level === "exceeded" ? "budgetExceeded" : "budgetAlert", {
      scope: t(`budgetScope.${spent.scope}`),
      period: t(`budgetPeriod.${spent.period}`),
    });
  else if (done && view.stopped?.reason) text = t(`stoppedAt.${view.stopped.reason}`);
  else if (done) text = actions > 0 ? t("say.done", { count: actions }) : t("success");
  else if (view.cancelRequested) text = t("stopping");
  else if (view.concluding) text = t("say.concluding");
  else if (view.pauseRequested) text = t("pauseRequested");
  else if (trouble) text = trouble;
  else if (phase === "queued") text = t(waits ? "say.held" : "say.queued");
  else if (held) text = t("say.held");
  else if (action) text = t("say.doing", { what: title(action.tool, action.title) });
  else if (view.text) text = t("say.answering");
  else if (at?.kind === "plan") text = t("say.doing", { what: at.title });
  else text = t("thinking");

  const canPause =
    (phase === "running" || phase === "queued") && !view.pauseRequested && !view.cancelRequested;
  // Its browser can be watched while it is open: starting, or closed again, there is nothing to see.
  const browsed = !done && view.steps.some((s) => s.tool?.startsWith("browser_"));
  const browser = useRunBrowser(runId, browsed);
  const browsing = browsed && browser.data?.open === true;
  const looked = !done && lookedAtScreen(view.steps);
  const buttons = (
    <>
      {/* At a limit, the panel under the steps says how to go on. */}
      {phase === "paused" && !atLimit && (
        <Explained info={tips(view.givesWay ? "run.resumeNow" : "run.resume")}>
          <Button
            size="compact-sm"
            radius="xl"
            variant="light"
            color="yellow"
            leftSection={<IconPlayerPlay size={14} aria-hidden="true" />}
            loading={resume.isPending}
            onClick={() => resume.mutate(runId, { onError: notify.error })}
          >
            {t(view.givesWay ? "resumeNow" : "resume")}
          </Button>
        </Explained>
      )}
      {browsing && (
        <Button
          size="compact-sm"
          radius="xl"
          variant="light"
          {...WRAPS}
          leftSection={<IconBrowser size={14} aria-hidden="true" />}
          onClick={onLive}
        >
          {t("live.open")}
        </Button>
      )}
      {looked && (
        <Button
          size="compact-xs"
          radius="xl"
          variant="light"
          {...WRAPS}
          leftSection={<IconDeviceDesktop size={14} aria-hidden="true" />}
          onClick={onScreen}
        >
          {t("live.screen")}
        </Button>
      )}
      {done && guide && (
        <Button
          size="compact-sm"
          radius="xl"
          variant="light"
          {...WRAPS}
          leftSection={<IconRoute size={14} aria-hidden="true" />}
          onClick={() => startGuide(guide.steps)}
        >
          {t("showMe")}
        </Button>
      )}
    </>
  );
  const hasButtons = (phase === "paused" && !atLimit) || browsing || looked || (done && guide !== null);
  return (
    <>
      <div className={`flex items-center gap-2 ${line}`}>
        {line ? (
          <Words text={text} />
        ) : (
          <p
            // Why it waits is read to its end: the name of the other request takes the first lines.
            className={`m-0 min-w-0 flex-1 text-start text-[13.5px] leading-snug ${view.givesWay ? "" : "line-clamp-3"}`}
            data-testid="run-now"
          >
            {text}
          </p>
        )}
        {/* The ways on are in the page, which may be anywhere. */}
        {atLimit && line && (
          <Button
            size="compact-sm"
            radius="xl"
            variant="light"
            color="yellow"
            className="shrink-0"
            onClick={() => seeAtLimit(runId)}
          >
            {see("see")}
          </Button>
        )}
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
      </div>
      {phase === "failed" && <Failure error={view.error} onRetry={onRetry} asking={asking} />}
      {phase === "cancelled" && (
        <div className="mt-2">
          <Explained info={tm("goesOn")}>
            <Button
              size="compact-sm"
              radius="xl"
              variant="light"
              leftSection={<IconRefresh size={14} aria-hidden="true" />}
              loading={asking}
              onClick={onRetry}
            >
              {tm("name")}
            </Button>
          </Explained>
        </div>
      )}
      {held?.blocked && !view.cancelRequested ? (
        <BlockedNote blocked={held.blocked} since={held.since} className="mt-2" />
      ) : (
        (phase === "queued" || phase === "running") &&
        !view.cancelRequested && (
          <SlowNote runId={runId} phase={phase} work={view.work} queuedAt={view.queuedAt} />
        )
      )}
      {hasButtons && <div className="mt-2.5 flex flex-wrap items-center gap-2">{buttons}</div>}
    </>
  );
}

/** Two lines beside the small sphere; when they are not enough, a press shows all of them. */
function Words({ text }: { text: string }) {
  /** The words shown whole: others that follow are short again. */
  const [whole, setWhole] = useState<string | null>(null);
  const [cut, setCut] = useState(false);
  const ref = useRef<HTMLSpanElement>(null);
  const open = whole === text;
  useEffect(() => {
    const el = ref.current;
    if (!el || open) return;
    const seen = new ResizeObserver(() => setCut(el.scrollHeight > el.clientHeight + 1));
    seen.observe(el);
    return () => seen.disconnect();
  }, [text, open, cut]);
  const words = (
    <span ref={ref} className="speech-words" data-whole={open || undefined}>
      {text}
    </span>
  );
  if (!cut)
    return (
      <p className="m-0 min-w-0 text-start" data-testid="run-now">
        {words}
      </p>
    );
  return (
    <UnstyledButton
      aria-expanded={open}
      onClick={() => setWhole(open ? null : text)}
      onBlur={() => setWhole(null)}
      className="min-w-0 text-start"
      data-testid="run-now"
    >
      {words}
    </UnstyledButton>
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
  const failure = modelFailure(error?.code);
  const modelFailed = error !== null && (failure !== null || error.code.startsWith("provider_"));
  const choice = useModelChoice(choicePlace(useCurrentWorkspace()), choiceFailed || modelFailed);
  const canChoose = choiceFailed || (modelFailed && choice.data?.allowed === true);
  const clearChoice = useClearModelChoice();
  const canReset = choiceFailed && (nextModel !== null || (choice.data?.kept ?? null) !== null);
  const tm = useTranslations("modelTrouble");
  if (!error) return null;
  return (
    <Alert color="red" variant="transparent" p={0} className="mt-1.5 text-start">
      <p className="m-0 text-xs [overflow-wrap:anywhere]">
        {failure
          ? tm(`failed.${failure}`)
          : choiceFailed
            ? t(`errors.${error.code}`)
            : error.code === "worker_lost"
              ? t("errors.worker_lost")
              : error.message}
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
      {providerSaid(failure) && error.message && (
        <div className="mt-1.5">
          <OriginalError text={error.message} apart />
        </div>
      )}
    </Alert>
  );
}
