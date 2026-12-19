"use client";

import { Button, Loader, Popover, SegmentedControl, TextInput } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import {
  IconAlertTriangle,
  IconArrowsExchange,
  IconFeather,
  IconPaperclip,
  IconBrain,
  IconBrowser,
  IconCheck,
  IconCircle,
  IconCircleDashed,
  IconCode,
  IconCoins,
  IconCpu,
  IconPlayerPause,
  IconPlayerPlay,
  IconRoute,
  IconShieldQuestion,
  IconX,
} from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import dynamic from "next/dynamic";
import { useEffect, useRef, useState } from "react";
import {
  useClearModelChoice,
  useContexts,
  useModelChoice,
  useDecideApproval,
  useMoveRunToTopic,
  usePauseRun,
  useResumeRun,
  useVoiceSettings,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { CHOICE_RUN_ERRORS } from "@/lib/modelChoice";
import { handoverReason } from "@/lib/liveBrowser";
import { formatMoney } from "@/lib/money";
import { speaker } from "@/lib/speaker";
import { speechText } from "@/lib/voice";
import { type PendingApproval, type RunStep, type RunView, isTerminal, useRunStream } from "@/lib/runStream";
import { useGuide } from "@/lib/guide";
import { openSubject, useUi } from "@/lib/store";
import { DisabledReason, InfoBadge, SubmitButton } from "./Explain";
import { ScriptReview } from "./panels/automations/Script";
import { choicePlace } from "./composer/ModelPicker";
import { useCurrentWorkspace } from "./WorkspaceIcon";
import { Select } from "./Select";
import { useToolTitle } from "@/lib/tools";

const LiveBrowser = dynamic(() => import("./LiveBrowser").then((m) => m.LiveBrowser));

/**
 * The contextual result surface for the current request: the user's words, the agent's plan and
 * actions, any confirmation it needs, then its answer as it streams. Plain text only (no HTML
 * injection); whitespace and line breaks kept.
 */
export function RunResult({
  runId,
  question,
  files = [],
  onPhase,
  speak = false,
}: {
  runId: string;
  question: string;
  /** Names of the attached files. */
  files?: string[];
  onPhase: (terminal: boolean) => void;
  /** Read the answer aloud when the voice settings say so (VO-001). */
  speak?: boolean;
}) {
  const t = useTranslations("run");
  const tc = useTranslations();
  const format = useFormatter();
  const view = useRunStream(runId);
  // Shown when a light model answered or handed over to act, when the person chose the model,
  // and when the run moved to the performance models for code (ADR-0076).
  const routed =
    view.routing !== null &&
    (view.routing.tier === "light" ||
      view.routing.tier === "performance" ||
      ["escalated", "chosen"].includes(view.routing.reason));
  const qc = useQueryClient();
  const openSettings = useUi((s) => s.openSettings);
  const pause = usePauseRun();
  const resume = useResumeRun();
  const done = isTerminal(view.phase);

  useEffect(() => onPhase(done), [done, onPhase]);

  // The answer read aloud when it completes on screen (not one already done when shown, and not
  // later when the settings change); in a conversation, listening follows.
  const voice = useVoiceSettings(speak);
  const locale = useLocale();
  const requestListen = useUi((s) => s.requestListen);
  const sawRunning = useRef(false);
  const decided = useRef(false);
  useEffect(() => {
    if (!done) sawRunning.current = true;
  }, [done]);
  useEffect(() => {
    const s = voice.data;
    if (!speak || decided.current || !done || !s) return;
    decided.current = true;
    if (!sawRunning.current || view.phase !== "succeeded" || !view.text || !s.speak_replies) return;
    void speaker.speak(speechText(view.text, t("codeOmitted")), {
      mode: s.mode,
      lang: locale,
      rate: s.rate,
      voice: s.voice,
      onEnd: () => {
        if (s.conversation) requestListen();
      },
      onError: (e) =>
        notifications.show({
          message: errorMessage(e, tc),
          color: "red",
          closeButtonProps: { "aria-label": tc("common.close") },
        }),
    });
  }, [speak, done, view.phase, view.text, voice.data, locale, requestListen, t, tc]);
  // What the agent shows opens once, when its answer just finished on this screen; reading an old
  // answer again, or reconnecting, only offers the button.
  const startGuide = useGuide((s) => s.start);
  const guided = useRef(false);
  const guide = view.guide;
  useEffect(() => {
    if (!speak || guided.current || !done || !guide) return;
    guided.current = true;
    if (sawRunning.current && view.phase === "succeeded") startGuide(guide.steps);
  }, [speak, done, guide, view.phase, startGuide]);
  // A new request or leaving the answer stops the reading.
  useEffect(() => () => speaker.stop(), []);
  // Tools may have changed what the profile shows (the agent's name, permissions...).
  useEffect(() => {
    if (done) void qc.invalidateQueries();
  }, [done, qc]);

  const needsModels =
    view.error && ["no_model_provider", "no_model_selected", "no_local_model"].includes(view.error.code);
  // A chosen model could not be used: choose another, or go back to the settings.
  const choiceFailed =
    view.error !== null && (CHOICE_RUN_ERRORS as readonly string[]).includes(view.error.code);
  const place = choicePlace(useCurrentWorkspace());
  const choice = useModelChoice(place, choiceFailed);
  const nextModel = useUi((s) => s.nextModel);
  const setNextModel = useUi((s) => s.setNextModel);
  const setModelPicker = useUi((s) => s.setModelPicker);
  const clearChoice = useClearModelChoice();
  const canReset = nextModel !== null || (choice.data?.kept ?? null) !== null;
  const pending = view.approvals.filter((a) => a.status === "pending");
  // Automations whose program the assistant wrote in this request, once per automation.
  const scripts = [
    ...new Set(
      view.steps
        .filter(
          (s) =>
            s.status === "succeeded" &&
            s.subject?.kind === "automation" &&
            (s.tool === "create_automation_script" || s.tool === "update_automation_script"),
        )
        .map((s) => s.subject?.id ?? ""),
    ),
  ].filter(Boolean);
  const onError = (e: unknown) =>
    notifications.show({
      message: errorMessage(e, tc),
      color: "red",
      closeButtonProps: { "aria-label": tc("common.close") },
    });
  const canPause = (view.phase === "running" || view.phase === "queued") && !view.pauseRequested;
  // The live view of the run's browser, when it used one (BR-002).
  const [live, setLive] = useState<{ reason?: string } | null>(null);
  const browsed = view.steps.some((s) => s.tool?.startsWith("browser_"));

  return (
    <section
      aria-live="polite"
      aria-busy={!done}
      className="mt-5 flex min-h-0 w-[min(680px,92vw)] flex-col gap-4 overflow-y-auto rounded-[20px] border border-line bg-surface/80 p-5 text-left shadow-[var(--shadow)] backdrop-blur"
    >
      <div className="flex shrink-0 items-center gap-3">
        <p className="m-0 min-w-0 flex-1 text-xs text-muted">
          <span className="font-medium">{t("you")}</span> ·{" "}
          <span className="whitespace-pre-wrap">{question}</span>
          {files.length > 0 && (
            <span className="mt-1 flex flex-wrap gap-1.5" aria-label={t("attached")}>
              {files.map((name, i) => (
                <span
                  key={`${name}-${i}`}
                  className="inline-flex items-center gap-1 rounded-lg bg-surface-2 px-2 py-0.5"
                >
                  <IconPaperclip size={12} aria-hidden="true" />
                  {name}
                </span>
              ))}
            </span>
          )}
        </p>
        {!done && view.phase !== "waiting_user" && (
          <>
            {view.phase === "paused" ? (
              <Button
                size="compact-xs"
                variant="light"
                leftSection={<IconPlayerPlay size={14} />}
                loading={resume.isPending}
                onClick={() => resume.mutate(runId, { onError })}
              >
                {t("resume")}
              </Button>
            ) : (
              <DisabledReason
                reason={canPause ? null : view.pauseRequested ? t("pauseRequested") : t("pauseNotNow")}
              >
                <Button
                  size="compact-xs"
                  variant="subtle"
                  color="gray"
                  leftSection={<IconPlayerPause size={14} />}
                  disabled={!canPause}
                  loading={pause.isPending}
                  onClick={() => pause.mutate(runId, { onError })}
                >
                  {view.pauseRequested ? t("pausing") : t("pause")}
                </Button>
              </DisabledReason>
            )}
          </>
        )}
      </div>
      {/* Questions for the user come first, right under the request. */}
      {pending.map((a) => (
        <ApprovalCard
          key={a.id}
          approval={a}
          onLive={
            a.tool === "browser_handover" ? () => setLive({ reason: handoverReason(a.summary) }) : undefined
          }
        />
      ))}
      {view.plan.length > 0 && (
        <div className="shrink-0" data-testid="run-plan">
          <p className="m-0 mb-2 text-xs font-medium text-muted">{t("plan")}</p>
          <ol className="m-0 list-none space-y-1 p-0">
            {view.plan.map((s, i) => (
              <li key={`${i}-${s.title}`} className="flex items-center gap-2 text-sm">
                {s.status === "done" ? (
                  <IconCheck size={14} className="shrink-0 text-ok" aria-hidden="true" />
                ) : s.status === "in_progress" ? (
                  <IconCircleDashed
                    size={14}
                    className="shrink-0 animate-spin text-accent"
                    aria-hidden="true"
                  />
                ) : (
                  <IconCircle size={14} className="shrink-0 text-muted" aria-hidden="true" />
                )}
                <span className={s.status === "done" ? "text-muted line-through" : undefined}>{s.title}</span>
                <span className="sr-only">{t(`planStatus.${s.status}`)}</span>
              </li>
            ))}
          </ol>
        </div>
      )}
      {(view.context || view.memory.length > 0) && <MemoryLine view={view} runId={runId} />}
      {view.steps.length > 0 && (
        <ul
          className="m-0 shrink-0 list-none space-y-1.5 p-0"
          aria-label={t("actions")}
          data-testid="run-steps"
        >
          {view.steps.map((s) => (
            <StepLine key={s.id} step={s} />
          ))}
        </ul>
      )}
      {browsed && (
        <Button
          size="compact-sm"
          variant="light"
          className="self-start"
          leftSection={<IconBrowser size={16} />}
          onClick={() => setLive({})}
        >
          {t("live.open")}
        </Button>
      )}
      {live && <LiveBrowser runId={runId} opened onClose={() => setLive(null)} reason={live.reason} />}
      {(view.fallbacks.length > 0 || view.budgets.length > 0 || routed) && (
        <ul className="m-0 flex shrink-0 list-none flex-col gap-1.5 p-0" data-testid="run-notices">
          {routed && view.routing && (
            <li className="flex items-start gap-2 text-xs text-muted" data-testid="run-routing">
              {view.routing.reason === "chosen" ? (
                <IconCpu size={14} className="mt-px shrink-0 text-accent" aria-hidden="true" />
              ) : view.routing.tier === "performance" ? (
                <IconCode size={14} className="mt-px shrink-0 text-accent" aria-hidden="true" />
              ) : view.routing.reason === "escalated" ? (
                <IconArrowsExchange size={14} className="mt-px shrink-0 text-accent" aria-hidden="true" />
              ) : (
                <IconFeather size={14} className="mt-px shrink-0 text-accent" aria-hidden="true" />
              )}
              {view.routing.reason === "chosen"
                ? t("chosen", {
                    model: view.routing.model,
                    when: t(`chosenFor.${view.routing.chosenBy === "kept" ? "kept" : "message"}`),
                  })
                : view.routing.reason === "writes_code"
                  ? t("writesCode", { model: view.routing.model })
                  : view.routing.reason === "code_helper"
                    ? t("codeHelper", { model: view.routing.model })
                    : view.routing.reason === "escalated"
                      ? t("escalated", { model: view.routing.model })
                      : t("light", { model: view.routing.model })}
            </li>
          )}
          {view.fallbacks.map((f, i) => (
            <li key={`f${i}`} className="flex items-start gap-2 text-xs text-muted">
              <IconArrowsExchange size={14} className="mt-px shrink-0 text-warn" aria-hidden="true" />
              {t("fallback", { from: f.fromModel, to: f.toModel, provider: f.toProvider })}
            </li>
          ))}
          {view.budgets.map((b, i) => (
            <li
              key={`b${i}`}
              className={`flex items-start gap-2 text-xs ${b.level === "exceeded" ? "text-danger" : "text-muted"}`}
            >
              <IconCoins size={14} className="mt-px shrink-0 text-warn" aria-hidden="true" />
              {t(b.level === "exceeded" ? "budgetExceeded" : "budgetAlert", {
                scope: t(`budgetScope.${b.scope}`),
                period: t(`budgetPeriod.${b.period}`),
              })}
            </li>
          ))}
        </ul>
      )}
      {view.phase === "paused" && <p className="m-0 shrink-0 text-xs text-muted">{t("paused")}</p>}
      <div className="shrink-0">
        <p className="m-0 mb-1.5 text-xs font-medium text-accent">{t("agent")}</p>
        {view.text ? (
          <p className="m-0 whitespace-pre-wrap text-[15px] leading-relaxed" data-testid="agent-reply">
            {view.text}
          </p>
        ) : (
          !done &&
          view.phase !== "paused" &&
          view.phase !== "waiting_user" && <p className="m-0 text-sm text-muted">{t("thinking")}</p>
        )}
        {view.phase === "cancelled" && <p className="m-0 mt-2 text-xs text-muted">{t("stopped")}</p>}
        {view.phase === "failed" && (
          <div role="alert" className="mt-2 flex items-start gap-2 text-sm text-danger">
            <IconAlertTriangle size={18} aria-hidden="true" className="mt-0.5 shrink-0" />
            <div>
              <p className="m-0 font-medium">{t("failed")}</p>
              {view.error && (
                <p className="m-0 mt-0.5 text-muted">
                  {choiceFailed ? t(`errors.${view.error.code}`) : view.error.message}
                </p>
              )}
              {choiceFailed && (
                <div className="mt-2 flex flex-wrap gap-2">
                  <Button size="compact-sm" variant="light" onClick={() => setModelPicker(true)}>
                    {t("chooseModel")}
                  </Button>
                  {canReset && (
                    <Button
                      size="compact-sm"
                      variant="subtle"
                      loading={clearChoice.isPending}
                      onClick={() => {
                        setNextModel(null);
                        if (choice.data?.kept)
                          clearChoice.mutate(undefined, {
                            onSuccess: () =>
                              notifications.show({ message: t("settingsBack"), color: "accent" }),
                            onError,
                          });
                      }}
                    >
                      {t("useSettings")}
                    </Button>
                  )}
                </div>
              )}
              {needsModels && (
                <Button size="compact-sm" variant="light" mt="xs" onClick={() => openSettings("models")}>
                  {t("openModels")}
                </Button>
              )}
            </div>
          </div>
        )}
      </div>
      {/* A program the assistant wrote waits for the person's approval, under the reply that
          presents it (ADR-0066). */}
      {scripts.map((id) => (
        <ScriptReview key={id} automationId={id} inChat />
      ))}
      {done && guide && (
        <Button
          size="compact-sm"
          variant="light"
          className="shrink-0 self-start"
          leftSection={<IconRoute size={16} aria-hidden="true" />}
          onClick={() => startGuide(guide.steps)}
        >
          {t("showMe")}
        </Button>
      )}
      {done && view.model && view.phase === "succeeded" && (
        <p className="m-0 shrink-0 text-[11px] text-muted">
          {t("usage", { model: view.model, tokens: view.tokens })}
          {view.currency && !view.costUnknown && (
            <> · {formatMoney(format, view.costMicros, view.currency)}</>
          )}
          {view.costUnknown && <> · {t("costUnknown")}</>}
          {view.estimated && <> · {t("estimated")}</>}
        </p>
      )}
    </section>
  );
}

/** Kinds a step can link to (see `openSubject`). */
const OPENABLE = new Set(["task", "automation", "person", "file", "app"]);

function StepLine({ step }: { step: RunStep }) {
  const t = useTranslations("run");
  const title = useToolTitle()(step.tool, step.title);
  const icon =
    step.status === "succeeded" ? (
      <IconCheck size={14} className="text-ok" aria-hidden="true" />
    ) : step.status === "running" ? (
      <Loader size={12} aria-hidden="true" />
    ) : step.status === "waiting_user" ? (
      <IconShieldQuestion size={14} className="text-warn" aria-hidden="true" />
    ) : (
      <IconX size={14} className="text-danger" aria-hidden="true" />
    );
  return (
    <li className="flex items-start gap-2 text-[13px]">
      <span className="mt-0.5 grid w-3.5 shrink-0 place-items-center">{icon}</span>
      <span className="min-w-0">
        <span className="font-medium">{title}</span>
        <span className="sr-only"> · {t(`stepStatus.${step.status}`)}</span>
        {step.summary && <span className="text-muted"> · {step.summary}</span>}
      </span>
      {step.subject && step.status === "succeeded" && OPENABLE.has(step.subject.kind) && (
        <Button
          size="compact-xs"
          variant="light"
          className="ml-auto shrink-0"
          aria-label={`${t(`openKind.${step.subject.kind}`)}: ${title}`}
          onClick={() => openSubject(step.subject)}
        >
          {t(`openKind.${step.subject.kind}`)}
        </Button>
      )}
    </li>
  );
}

function ApprovalCard({ approval, onLive }: { approval: PendingApproval; onLive?: () => void }) {
  const t = useTranslations("run.approval");
  // The assistant handed the browser over: the answer is "done" or "stop".
  const handover = onLive !== undefined;
  const tc = useTranslations();
  const decide = useDecideApproval();
  const title = useToolTitle();
  const [remember, setRemember] = useState<"once" | "day" | "always">("once");
  const answer = (approve: boolean) =>
    decide.mutate(
      { id: approval.id, approve, remember: approve ? remember : "once" },
      {
        onError: (e) =>
          notifications.show({
            message: errorMessage(e, tc),
            color: "red",
            closeButtonProps: { "aria-label": tc("common.close") },
          }),
      },
    );
  return (
    <div
      role="group"
      aria-labelledby={`approval-${approval.id}`}
      className="flex shrink-0 flex-col gap-3 rounded-2xl border border-accent/40 bg-bg p-4"
      data-testid="approval-card"
    >
      <div className="flex items-center gap-2">
        <IconShieldQuestion size={18} className="shrink-0 text-accent" aria-hidden="true" />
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
      <p className="m-0 whitespace-pre-wrap break-words text-xs text-muted">
        {handover ? handoverReason(approval.summary) : approval.summary}
      </p>
      {approval.reason === "outside_content" && (
        <p className="m-0 text-[11px] text-muted" data-testid="approval-outside-content">
          {t("outsideContent")}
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
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        {approval.canRemember ? (
          <SegmentedControl
            size="xs"
            value={remember}
            onChange={(v) => setRemember(v as typeof remember)}
            aria-label={t("remember")}
            data={[
              { value: "once", label: t("once") },
              { value: "day", label: t("day") },
              { value: "always", label: t("always") },
            ]}
          />
        ) : (
          <p className="m-0 text-[11px] text-muted">{t("everyTime")}</p>
        )}
        <div className="ml-auto flex gap-2">
          <Button
            size="compact-sm"
            variant="default"
            disabled={decide.isPending}
            onClick={() => answer(false)}
          >
            {handover ? t("handover.stop") : t("deny")}
          </Button>
          <Button size="compact-sm" loading={decide.isPending} onClick={() => answer(true)}>
            {handover ? t("handover.done") : t("approve")}
          </Button>
        </div>
      </div>
    </div>
  );
}

/** Which topic the message was filed under and what memory was used, with the details on demand. */
function MemoryLine({ view, runId }: { view: RunView; runId: string }) {
  const t = useTranslations("run");
  // A correction made here wins over what the router decided.
  const [moved, setMoved] = useState<{ id: string; title: string; created: boolean } | null>(null);
  const context = moved ?? view.context;
  const summary = [
    context &&
      (context.created ? t("topicNew", { title: context.title }) : t("topic", { title: context.title })),
    view.memory.length > 0 && t("memoryUsed", { count: view.memory.length }),
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <div className="flex shrink-0 items-start gap-2">
      <details className="min-w-0 flex-1 text-xs text-muted" data-testid="run-memory">
        <summary className="flex cursor-pointer list-none items-center gap-2">
          <IconBrain size={14} className="shrink-0 text-accent" aria-hidden="true" />
          <span>{summary}</span>
        </summary>
        {view.memory.length > 0 && (
          <ul className="m-0 mt-2 flex list-none flex-col gap-1.5 p-0 pl-[22px]">
            {view.memory.map((m) => (
              <li key={`${m.kind}-${m.id}`}>
                <span className="text-[color:var(--mantine-color-text)]">{m.snippet}</span>
                <span>
                  {" · "}
                  {m.kind === "chunk"
                    ? t("fromDocument", { title: m.sourceTitle ?? "—" })
                    : t(`memoryStatus.${m.status}`)}
                </span>
              </li>
            ))}
          </ul>
        )}
      </details>
      {context && (
        <ChangeTopic
          runId={runId}
          current={context.id}
          onMoved={(c) => setMoved({ id: c.context_id, title: c.title, created: c.created })}
        />
      )}
    </div>
  );
}

/** Moves the exchange to another topic, or a new one, when it was filed under the wrong one. */
function ChangeTopic({
  runId,
  current,
  onMoved,
}: {
  runId: string;
  current: string;
  onMoved: (c: { context_id: string; title: string; created: boolean }) => void;
}) {
  const t = useTranslations("run.changeTopic");
  const tc = useTranslations();
  const [opened, setOpened] = useState(false);
  const [target, setTarget] = useState<string | null>(null);
  const [title, setTitle] = useState("");
  const topics = useContexts(false);
  const move = useMoveRunToTopic();
  const options = (topics.data ?? [])
    .filter((c) => c.id !== current && !c.merged_into)
    .map((c) => ({ value: c.id, label: c.title }));
  const submit = (body: { context_id?: string; title?: string }) =>
    move.mutate(
      { id: runId, ...body },
      {
        onSuccess: (c) => {
          onMoved(c);
          setOpened(false);
          setTarget(null);
          setTitle("");
          notifications.show({
            message: t("done", { title: c.title }),
            color: "accent",
            closeButtonProps: { "aria-label": tc("common.close") },
          });
        },
        onError: (e) =>
          notifications.show({
            message: errorMessage(e, tc),
            color: "red",
            closeButtonProps: { "aria-label": tc("common.close") },
          }),
      },
    );
  return (
    <Popover opened={opened} onChange={setOpened} position="bottom-end" width={300} shadow="md" trapFocus>
      <Popover.Target>
        <Button size="compact-xs" variant="subtle" color="gray" onClick={() => setOpened((o) => !o)}>
          {t("open")}
        </Button>
      </Popover.Target>
      <Popover.Dropdown aria-label={t("title")}>
        <div className="flex flex-col gap-3">
          <p className="m-0 text-xs text-muted">{t("intro")}</p>
          <div className="flex items-end gap-2">
            <Select
              className="flex-1"
              size="xs"
              label={t("existing")}
              placeholder={t("pick")}
              data={options}
              value={target}
              onChange={setTarget}
              nothingFoundMessage={t("none")}
              comboboxProps={{ withinPortal: false }}
            />
            <DisabledReason reason={target ? null : t("needs")}>
              <Button
                size="xs"
                disabled={!target}
                loading={move.isPending && !!target}
                onClick={() => target && submit({ context_id: target })}
              >
                {t("move")}
              </Button>
            </DisabledReason>
          </div>
          <form
            className="flex items-end gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (title.trim()) submit({ title: title.trim() });
            }}
          >
            <TextInput
              className="flex-1"
              size="xs"
              label={t("new")}
              value={title}
              maxLength={200}
              onChange={(e) => setTitle(e.currentTarget.value)}
            />
            <SubmitButton size="xs" variant="default" disabled={!title.trim()}>
              {t("create")}
            </SubmitButton>
          </form>
        </div>
      </Popover.Dropdown>
    </Popover>
  );
}
