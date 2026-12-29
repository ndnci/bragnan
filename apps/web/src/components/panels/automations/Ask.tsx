"use client";

import { Button, Textarea, Tooltip, UnstyledButton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconAdjustments,
  IconChevronRight,
  IconClockPause,
  IconMessage2,
  IconMessageCircle,
  IconSparkles,
  IconTool,
  type Icon,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useAgentReady,
  useAskAboutAutomation,
  useAutomationRuns,
  type Automation,
  type AutomationRun,
} from "@/lib/api";
import { useUi } from "@/lib/store";
import { DisabledReason, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Notice } from "../../Notice";
import { useNotify } from "../ui";

/** What is asked most often of an automation: one click each. */
type Idea = "repair" | "clearer" | "calmer" | "better";

const ICONS: Record<Idea, Icon> = {
  repair: IconTool,
  clearer: IconMessage2,
  calmer: IconClockPause,
  better: IconAdjustments,
};

/** Runs that failed in a row before it is said (`FAILURES` of `crates/automations/src/care.rs`). */
const FAILURES = 3;

/** How bad it is: paused by Bragnan, failing each time, or only the last time. */
export function troubleOf(
  a: Pick<Automation, "gave_up" | "status">,
  runs: AutomationRun[] | undefined,
): "paused" | "failing" | "failed" | null {
  if (a.gave_up && a.status !== "active") return "paused";
  if (!lastFailure(runs)) return null;
  const over = (runs ?? []).filter((r) => r.status === "succeeded" || r.status === "failed");
  const last = over.slice(0, FAILURES);
  return last.length === FAILURES && last.every((r) => r.status === "failed") ? "failing" : "failed";
}

/** The last run that ended, when it failed. */
export function lastFailure(runs: AutomationRun[] | undefined): AutomationRun | null {
  const last = runs?.find((r) => r.status === "succeeded" || r.status === "failed");
  return last?.status === "failed" ? last : null;
}

/** Those that make sense for this one: nothing to repair in what works, no message to shorten in a task. */
export function ideasFor(a: Pick<Automation, "action" | "trigger">, failed: boolean): Idea[] {
  return [
    ...(failed ? (["repair"] as const) : []),
    ...(a.action === "agent_run" || a.action === "script" ? (["clearer"] as const) : []),
    ...(a.trigger === "schedule" ? (["calmer"] as const) : []),
    "better",
  ];
}

/**
 * Starts the request (ADR-0187) and shows it: the assistant is told which automation it is about, and reads its settings and its
 * last runs by itself.
 */
function useAsk(a: Automation) {
  const t = useTranslations("automations.ask");
  const format = useFormatter();
  const notify = useNotify();
  const agent = useAgentReady();
  const openRequest = useUi((s) => s.openRequest);
  const ask = useAskAboutAutomation();
  const missing = !agent.loading && !agent.ready;
  const send = (text: string) => {
    const question = text.trim();
    if (!question || missing || ask.isPending) return;
    ask.mutate(
      { id: a.id, text: question },
      {
        onSuccess: ({ run }) => openRequest({ id: run.id, question, conversationId: run.conversation_id }),
        onError: notify.error,
      },
    );
  };
  const repair = (run: AutomationRun) =>
    send(
      t("requests.repairRun", {
        name: a.name,
        when: format.dateTime(new Date(run.scheduled_for), {
          dateStyle: "medium",
          timeStyle: "short",
          timeZone: a.timezone,
        }),
      }),
    );
  return { send, repair, pending: ask.isPending, reason: missing ? t("noModel") : null };
}

/** On an automation's page, above its settings: ask for a change, or for what just failed to be repaired. */
export function AskBar({ automation: a }: { automation: Automation }) {
  const tips = useTranslations("tips");
  const t = useTranslations("automations.ask");
  const tt = useTranslations("automations.trouble");
  const go = useUi((s) => s.go);
  const runs = useAutomationRuns(a.id).data;
  // A correction that waits for the person, below, says it already.
  const failure = a.proposal || a.script_pending ? null : lastFailure(runs);
  const trouble = troubleOf(a, runs);
  const { repair, pending, reason } = useAsk(a);
  const other = (
    <Button
      size="compact-sm"
      variant={failure ? "default" : "light"}
      leftSection={<IconSparkles size={14} aria-hidden="true" />}
      onClick={() => go({ panel: "automations", automation: a.id, ask: true })}
    >
      {t(failure ? "other" : "button")}
    </Button>
  );
  if (!failure)
    return (
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-3 rounded-2xl border border-line bg-bg px-4 py-3"
        data-testid="automation-ask"
      >
        <p className="m-0 min-w-0 flex-[1_1_260px] text-sm text-muted">{t("bar")}</p>
        {other}
      </div>
    );
  return (
    <Alert
      color="yellow"
      variant="light"
      className="shrink-0"
      title={trouble === "paused" || trouble === "failing" ? tt(trouble) : t("failed")}
      data-testid="automation-ask"
    >
      <div className="flex flex-col items-start gap-3">
        <p className="m-0 text-sm">
          {(trouble === "paused" || trouble === "failing") && <>{tt(`${trouble}About`)} </>}
          {t("failedAbout")}
        </p>
        <div className="flex flex-wrap gap-2">
          <DisabledReason info={tips("repair")} reason={reason}>
            <Button
              size="compact-sm"
              leftSection={<IconTool size={14} aria-hidden="true" />}
              disabled={reason !== null}
              loading={pending}
              onClick={() => repair(failure)}
            >
              {t("repair")}
            </Button>
          </DisabledReason>
          {other}
        </div>
      </div>
    </Alert>
  );
}

/** Beside a run that failed, in the history. */
export function RepairRun({ automation: a, run }: { automation: Automation; run: AutomationRun }) {
  const t = useTranslations("automations.ask");
  const { repair, pending, reason } = useAsk(a);
  return (
    <DisabledReason reason={reason}>
      <Tooltip label={t("repairAbout")} disabled={reason !== null} multiline w={260}>
        <Button
          size="compact-xs"
          variant="light"
          leftSection={<IconTool size={12} aria-hidden="true" />}
          disabled={reason !== null}
          loading={pending}
          onClick={() => repair(run)}
        >
          {t("repair")}
        </Button>
      </Tooltip>
    </DisabledReason>
  );
}

/** The window: one click on what is asked most often, or one's own words. */
export function AskWindow({
  automation: a,
  onClose,
}: {
  automation: Automation | null;
  onClose: () => void;
}) {
  const t = useTranslations("automations.ask");
  return (
    <FormModal opened={a !== null} onClose={onClose} title={a ? t("title", { name: a.name }) : ""}>
      {a && <AskForm automation={a} onClose={onClose} />}
    </FormModal>
  );
}

function AskForm({ automation: a, onClose }: { automation: Automation; onClose: () => void }) {
  const t = useTranslations("automations.ask");
  const failure = lastFailure(useAutomationRuns(a.id).data);
  const [words, setWords] = useState("");
  const { send, repair, pending, reason } = useAsk(a);
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        send(words);
      }}
    >
      <p className="m-0 text-sm text-muted">{t("about")}</p>
      {reason && <Notice tone="warn">{reason}</Notice>}
      <ul className="m-0 grid list-none grid-cols-1 gap-2 p-0 sm:grid-cols-2" aria-label={t("ideasLabel")}>
        {ideasFor(a, failure !== null).map((idea) => {
          const Mark = ICONS[idea];
          return (
            <li key={idea}>
              <UnstyledButton
                className="flex h-full w-full items-start gap-3 rounded-xl border border-line bg-surface px-3 py-2.5 text-start enabled:hover:border-accent disabled:opacity-60"
                disabled={reason !== null || pending}
                data-reason-shown
                onClick={() =>
                  idea === "repair" && failure
                    ? repair(failure)
                    : send(t(`requests.${idea}`, { name: a.name }))
                }
              >
                <Mark size={18} aria-hidden="true" className="mt-0.5 shrink-0 text-accent" />
                <span className="min-w-0 flex-1">
                  <span className="block text-sm font-medium">{t(`ideas.${idea}.name`)}</span>
                  <span className="block text-xs text-muted">{t(`ideas.${idea}.about`)}</span>
                </span>
                <IconChevronRight size={16} aria-hidden="true" className="mt-0.5 shrink-0 text-muted" />
              </UnstyledButton>
            </li>
          );
        })}
      </ul>
      <Textarea
        data-autofocus
        label={t("words")}
        placeholder={t("example")}
        autosize
        minRows={2}
        maxRows={8}
        maxLength={4000}
        value={words}
        onChange={(e) => setWords(e.currentTarget.value)}
      />
      <FormActions onCancel={onClose}>
        <SubmitButton
          leftSection={<IconMessageCircle size={16} aria-hidden="true" />}
          loading={pending}
          disabled={!words.trim() || reason !== null}
          reason={reason ?? undefined}
        >
          {t("send")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
