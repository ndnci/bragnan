"use client";

import { Button, Loader, Popover, Spoiler, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconArrowsExchange,
  IconBrain,
  IconBrowser,
  IconCheck,
  IconCoins,
  IconCpu,
  IconDeviceDesktop,
  IconFeather,
  IconFolderPlus,
  IconFolders,
  IconPhoto,
  IconShieldQuestion,
  IconX,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState, type ReactNode } from "react";
import { Notice } from "@/components/Notice";
import type { ActivityStep } from "@/lib/activityGraph";
import { useContexts, useMoveRunToTopic, useRunBrowser } from "@/lib/api";
import { useTopic } from "@/lib/board";
import { longLabel } from "@/lib/longLabel";
import { PROFILE_ICONS } from "@/lib/profiles";
import { lookedAtScreen } from "@/lib/runSteps";
import { isTerminal, type RunView } from "@/lib/runStream";
import { openSubject, useUi } from "@/lib/store";
import { useToolTitle } from "@/lib/tools";
import { DisabledReason, SubmitButton } from "../Explain";
import { useFormOpen } from "../FormModal";
import { LargeWindow } from "../LargeWindow";
import { RunDetail } from "../panels/activity/RunDetail";
import { useNotify } from "../panels/ui";
import { Select } from "../Select";
import { Attached } from "./Attached";
import { BlockedNote } from "./BlockedNote";
import { LimitsSection } from "./RequestLimits";

/**
 * Everything about the request on screen, as Activity tells it but for this one alone: what was
 * asked, the topic and the memories used, which model answered and what it cost, then the map of
 * what it did with each action under it.
 */
export function RunDetails({
  opened,
  onClose,
  runId,
  question,
  files,
  view,
  onLive,
  onScreen,
}: {
  opened: boolean;
  onClose: () => void;
  runId: string;
  question: string;
  /** Names of the files sent with it from here; unknown for a request opened later. */
  files?: string[];
  view: RunView;
  onLive: () => void;
  onScreen: () => void;
}) {
  const t = useTranslations("run");
  // The live view opens over this window: Escape closes it first, then this one.
  const formOpen = useFormOpen();
  const openFile = useUi((s) => s.openFile);
  const browsed = view.steps.some((s) => s.tool?.startsWith("browser_"));
  const { data: browser } = useRunBrowser(runId, opened && browsed);
  const picture = browser?.first_picture;
  return (
    <LargeWindow
      opened={opened}
      onClose={onClose}
      size={900}
      closeOnEscape={!formOpen}
      title={<span className="text-[19px] font-semibold tracking-[-0.4px]">{t("details.title")}</span>}
    >
      <div className="flex flex-col gap-5" data-testid="run-details">
        <RunDetail
          id={runId}
          heading={<Question runId={runId} question={question} files={files} />}
          list={(steps, onSelect) => <StepList steps={steps} view={view} onSelect={onSelect} />}
        >
          {(view.context || view.memory.length > 0) && <MemoryLine view={view} runId={runId} />}
          <Notices view={view} />
          <LimitsSection runId={runId} view={view} />
          {picture && (
            <Button
              size="compact-sm"
              variant="light"
              className="self-start"
              leftSection={<IconPhoto size={16} aria-hidden="true" />}
              onClick={() => openFile(picture)}
            >
              {t("live.pictures", { count: browser.pictures })}
            </Button>
          )}
          {!isTerminal(view.phase) && lookedAtScreen(view.steps) && (
            <Button
              size="compact-sm"
              variant="light"
              className="self-start"
              leftSection={<IconDeviceDesktop size={16} aria-hidden="true" />}
              onClick={onScreen}
            >
              {t("live.screen")}
            </Button>
          )}
          {browsed && browser?.open && (
            <Button
              size="compact-sm"
              variant="light"
              className="self-start"
              leftSection={<IconBrowser size={16} aria-hidden="true" />}
              onClick={onLive}
            >
              {t("live.open")}
            </Button>
          )}
        </RunDetail>
      </div>
    </LargeWindow>
  );
}

/** A long question starts folded: what this window is about is under it, and it can be a whole page. */
function Question({ runId, question, files }: { runId: string; question: string; files?: string[] }) {
  const tc = useTranslations("common");
  return (
    <div>
      <Spoiler
        maxHeight={118}
        showLabel={tc("showMore")}
        hideLabel={tc("showLess")}
        classNames={{ control: "text-xs" }}
      >
        <h3 className="m-0 whitespace-pre-wrap text-[15px] font-semibold [overflow-wrap:anywhere]" dir="auto">
          {question}
        </h3>
      </Spoiler>
      <Attached runId={runId} names={files} />
    </div>
  );
}

/** What is worth knowing about the model that answered: how it was chosen, what it replaced, what is left to spend. */
function Notices({ view }: { view: RunView }) {
  const t = useTranslations("run");
  const { routing } = view;
  // Told when a light model answered or handed over to act, when the person chose the model, and
  // when the run moved to the performance models for code (ADR-0076).
  const routed =
    routing && (routing.tier !== "main" || ["escalated", "chosen", "pictures"].includes(routing.reason))
      ? routing
      : null;
  // The cost is with the model and the tokens above: here, what makes it less than exact.
  const cost = [view.costUnknown && t("costUnknown"), view.estimated && t("estimated")].filter(Boolean);
  if (!routed && view.fallbacks.length === 0 && view.budgets.length === 0 && cost.length === 0) return null;
  const line = (key: string, icon: ReactNode, text: string, alert = false, testId?: string) => (
    <li
      key={key}
      data-testid={testId}
      className={alert ? undefined : "flex items-start gap-2 text-xs text-muted"}
    >
      {alert ? (
        <Notice>{text}</Notice>
      ) : (
        <>
          <span className="mt-px shrink-0" aria-hidden="true">
            {icon}
          </span>
          {text}
        </>
      )}
    </li>
  );
  return (
    <ul className="m-0 flex list-none flex-col gap-1.5 p-0" data-testid="run-notices">
      {routed && line("routing", routingIcon(routed), routingText(t, routed), false, "run-routing")}
      {view.fallbacks.map((f, i) =>
        line(
          `f${i}`,
          <IconArrowsExchange size={14} className="text-warn" />,
          t("fallback", { from: f.fromModel, to: f.toModel, provider: f.toProvider }),
        ),
      )}
      {view.budgets.map((b, i) =>
        line(
          `b${i}`,
          <IconCoins size={14} className="text-warn" />,
          t(b.level === "exceeded" ? "budgetExceeded" : "budgetAlert", {
            scope: t(`budgetScope.${b.scope}`),
            period: t(`budgetPeriod.${b.period}`),
          }),
          b.level === "exceeded",
        ),
      )}
      {cost.length > 0 &&
        line("cost", <IconCoins size={14} />, t("costNote", { note: cost.join(" · ") }), false, "run-cost")}
    </ul>
  );
}

type Routing = NonNullable<RunView["routing"]>;

function routingIcon({ reason, tier }: Routing): ReactNode {
  const Icon =
    reason === "chosen"
      ? IconCpu
      : tier === "performance"
        ? PROFILE_ICONS.performance
        : reason === "escalated" || reason === "pictures"
          ? IconArrowsExchange
          : IconFeather;
  return <Icon size={14} className="text-accent" />;
}

function routingText(
  t: ReturnType<typeof useTranslations<"run">>,
  { reason, model, chosenBy }: Routing,
): string {
  switch (reason) {
    case "chosen":
      return t("chosen", { model, when: t(`chosenFor.${chosenBy === "kept" ? "kept" : "message"}`) });
    case "writes_code":
      return t("writesCode", { model });
    case "code_helper":
      return t("codeHelper", { model });
    case "stuck":
      return t("stuck", { model });
    case "escalated":
      return t("escalated", { model });
    case "pictures":
      return t("readsPictures", { model });
    default:
      return t("light", { model });
  }
}

/** Kinds a step can link to (see `openSubject`). */
const OPENABLE = new Set([
  "task",
  "goal",
  "pack",
  "automation",
  "person",
  "file",
  "app",
  "api",
  "workshop",
  "training",
  "teaching",
  "robot",
  "run",
]);

/** Each action in order, with what came out of it and a way to open what it made. */
function StepList({
  steps,
  view,
  onSelect,
}: {
  steps: ActivityStep[];
  view: RunView;
  onSelect: (id: string) => void;
}) {
  const t = useTranslations("run");
  const title = useToolTitle();
  const subjects = new Map(view.steps.map((s) => [s.id, s.subject]));
  const blocked = new Map(view.steps.map((s) => [s.id, s.blocked]));
  const traps = new Map(view.steps.map((s) => [s.id, s.trap]));
  return (
    <ul className="m-0 flex list-none flex-col gap-0.5 p-0" aria-label={t("actions")} data-testid="run-steps">
      {steps.map((step) => {
        const name = title(step.tool, step.title);
        const subject = subjects.get(step.id);
        // It waited for a place, and there was none in the end.
        const trap = traps.get(step.id);
        const full = step.status === "failed" ? blocked.get(step.id) : null;
        return (
          <li key={step.id} className="flex flex-wrap items-start gap-x-2 text-[13px]">
            <button
              type="button"
              onClick={() => onSelect(step.id)}
              className="flex min-w-0 flex-1 items-start gap-2 rounded-lg px-2 py-1.5 text-start hover:bg-surface-2"
            >
              <span className="mt-0.5 grid w-3.5 shrink-0 place-items-center">
                <StatusIcon status={step.status} />
              </span>
              <span className="min-w-0 [overflow-wrap:anywhere]">
                <span className="font-medium">{name}</span>
                <span className="sr-only"> · {t(`stepStatus.${step.status}`)}</span>
                {step.summary && !full && <span className="text-muted"> · {step.summary}</span>}
              </span>
            </button>
            {subject && step.status === "succeeded" && OPENABLE.has(subject.kind) && (
              <Button
                size="compact-xs"
                variant="light"
                className="mt-1.5 shrink-0"
                aria-label={`${t(`openKind.${subject.kind}`)}: ${name}`}
                onClick={() => openSubject(subject)}
              >
                {t(`openKind.${subject.kind}`)}
              </Button>
            )}
            {trap && (
              <Alert
                color="orange"
                variant="light"
                p="xs"
                className="mb-2 ms-7.5 basis-full"
                data-testid="step-trap"
              >
                {t(`trap.${trap}`)}
              </Alert>
            )}
            {full && <BlockedNote blocked={full} className="basis-full ps-7.5 pe-2 pb-2" />}
          </li>
        );
      })}
    </ul>
  );
}

function StatusIcon({ status }: { status: string }) {
  if (status === "succeeded") return <IconCheck size={14} className="text-ok" aria-hidden="true" />;
  if (status === "running" || status === "pending") return <Loader size={12} aria-hidden="true" />;
  if (status === "waiting_user")
    return <IconShieldQuestion size={14} className="text-warn" aria-hidden="true" />;
  return <IconX size={14} className="text-danger" aria-hidden="true" />;
}

/** Which topic the message was filed under and what memory was used, with the details on demand. */
function MemoryLine({ view, runId }: { view: RunView; runId: string }) {
  const t = useTranslations("run");
  const [moved, setMoved] = useState<{ id: string; title: string; created: boolean } | null>(null);
  // Where it is now, by its name of now: it may have been moved since it was filed, here, beside its
  // answer or on another device, and its topic renamed.
  const topic = useTopic(runId).data;
  const filed = moved ?? view.context;
  const context =
    filed && topic?.context_id
      ? {
          id: topic.context_id,
          title: topic.title ?? filed.title,
          created: filed.created && filed.id === topic.context_id,
        }
      : filed;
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
          <ul className="m-0 mt-2 flex list-none flex-col gap-1.5 p-0 ps-[22px]">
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
export function ChangeTopic({
  runId,
  current,
  way,
  onMoved,
}: {
  runId: string;
  current: string;
  /** Only a topic there is, or only a new one: a button for each, beside the answer. */
  way?: "existing" | "new";
  onMoved: (c: { context_id: string; title: string; created: boolean }) => void;
}) {
  const t = useTranslations("run.changeTopic");
  const notify = useNotify();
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
          notify.saved(t("done", { title: c.title }));
        },
        onError: notify.error,
      },
    );
  const Icon = way === "new" ? IconFolderPlus : IconFolders;
  return (
    <Popover opened={opened} onChange={setOpened} position="bottom-end" width={300} shadow="md" trapFocus>
      <Popover.Target>
        <Button
          size="compact-xs"
          variant="subtle"
          color="gray"
          className="max-w-full"
          styles={longLabel}
          leftSection={way && <Icon size={13} aria-hidden="true" />}
          onClick={() => setOpened((o) => !o)}
        >
          {t(way ? `open_${way}` : "open")}
        </Button>
      </Popover.Target>
      <Popover.Dropdown aria-label={t("title")}>
        <div className="flex flex-col gap-3">
          <p className="m-0 text-xs text-muted">{t(way ? "follows" : "intro")}</p>
          {way !== "new" && (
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
          )}
          {way !== "existing" && (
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
                label={t(way ? "name" : "new")}
                value={title}
                maxLength={200}
                onChange={(e) => setTitle(e.currentTarget.value)}
              />
              <SubmitButton size="xs" variant="default" disabled={!title.trim()}>
                {t("create")}
              </SubmitButton>
            </form>
          )}
        </div>
      </Popover.Dropdown>
    </Popover>
  );
}
