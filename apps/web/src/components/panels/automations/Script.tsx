"use client";

import { ActionIcon, Button, NumberInput, SegmentedControl, Switch, Tooltip } from "@mantine/core";
import {
  IconArrowLeft,
  IconCheck,
  IconCode,
  IconInfinity,
  IconPlayerPlay,
  IconTestPipe,
  IconTrash,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { Terminal } from "@/components/Terminal";
import { confirmAction } from "@/components/Confirm";
import {
  useAutomationScripts,
  useAutomations,
  useDecideAutomationScript,
  useDeleteAutomation,
  useRunAutomation,
  useSetAutomationPastLimits,
  useSetAutomationPaused,
  useSetAutomationSchedule,
  useSetAutomationScriptAlways,
  type Automation,
  type AutomationScript,
} from "@/lib/api";
import { DEFAULT_SIMPLE, fromRrule, toRrule, type Simple } from "@/lib/schedule";
import { useUi } from "@/lib/store";
import { ProgramText } from "../../answer/ProgramText";
import { AnswerMenu } from "../../AnswerMenu";
import { DisabledReason, InfoBadge } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Notice } from "../../Notice";
import { Card, ListSkeleton, useNotify } from "../ui";
import { SimpleBuilder } from "./Editor";
import { PastLimits } from "./PastLimits";
import { Rules } from "./Rules";
import { describeTrigger } from "./describe";

type Use = { tool: string; name?: string; operation?: string; per_day?: number };

/** What a program does in Bragnan by itself (ADR-0290), in words. */
function useUsed() {
  const t = useTranslations("automations.script.uses");
  return (u: Use) =>
    t.has(u.tool)
      ? t(u.tool, { name: u.name ?? "", operation: u.operation ?? "", count: u.per_day ?? 0 })
      : u.tool;
}

/** Those that hand the program something of the person's. */
const READS = new Set([
  "find_rows",
  "list_tasks",
  "find_files",
  "read_file",
  "calendar_list_events",
  "api_read",
]);

type Permission = { tool: string; per_day: number; label: string };

/** What a version may do: its sites, its wakes of the assistant, its permissions. */
function Facts({ v }: { v: AutomationScript }) {
  const t = useTranslations("automations.script");
  const permissions = (v.permissions ?? []) as Permission[];
  const uses = (v.uses ?? []) as Use[];
  const used = useUsed();
  return (
    <ul className="m-0 flex list-none flex-col gap-1 p-0 text-xs" aria-label={t("factsLabel")}>
      <li>
        <span className="text-muted">{t("sites")} </span>
        {v.sites.length > 0 ? v.sites.join(", ") : t("noSites")}
      </li>
      <li>
        <span className="text-muted">{t("place.label")} </span>
        {v.place === "workshop" ? t("place.workshop", { minutes: v.minutes }) : t("place.sandbox")}
        {v.place === "workshop" && v.sites.length > 0 && ` ${t("place.workshopOnline")}`}
      </li>
      {uses.length > 0 && (
        <li>
          <span className="text-muted">{t("uses.label")}</span>
          <ul className="m-0 mt-0.5 flex list-disc flex-col gap-0.5 ps-5" data-testid="script-uses">
            {uses.map((u) => (
              <li key={[u.tool, u.name, u.operation].join(" ")}>{used(u)}</li>
            ))}
          </ul>
          {v.sites.length > 0 && uses.some((u) => READS.has(u.tool)) && (
            <p className="m-0 mt-0.5">{t("uses.online")}</p>
          )}
        </li>
      )}
      <li>
        <span className="text-muted">{t("wakes")} </span>
        {v.max_wakes_per_day > 0 ? t("wakesPerDay", { count: v.max_wakes_per_day }) : t("noWakes")}
      </li>
      {v.max_wakes_per_day > 0 && v.wake_prompt && (
        <li>
          <span className="text-muted">{t("wakePrompt")} </span>“{v.wake_prompt}”
        </li>
      )}
      {permissions.map((p) => (
        <li key={p.tool + p.label}>
          <span className="text-muted">{t("withoutAsking")} </span>
          {t("permission", { label: p.label, count: p.per_day })}
        </li>
      ))}
    </ul>
  );
}

/** The program itself and its tests, each folded: the person can read every line before approving. */
function Program({ v, open = false }: { v: AutomationScript; open?: boolean }) {
  const t = useTranslations("automations.script");
  return (
    <>
      <details open={open}>
        <summary className="flex cursor-pointer items-center gap-1 text-xs text-muted">
          <IconCode size={14} aria-hidden="true" />
          {t("showProgram", { language: v.language === "node" ? "Node.js" : "Python" })}
        </summary>
        <ProgramText text={v.code} language={v.language} />
      </details>
      {v.tests && (
        <details data-testid="script-tests">
          <summary className="flex cursor-pointer items-center gap-1 text-xs text-muted">
            <IconTestPipe size={14} aria-hidden="true" />
            {t("showTests")}
          </summary>
          <ProgramText text={v.tests} language={v.language} />
        </details>
      )}
    </>
  );
}

type Checks = { ran: number; failed?: string[]; log?: string };

/** How the checks written with the program ended; what they printed is worth reading when one failed. */
function Checked({ checks }: { checks: Checks }) {
  const t = useTranslations("automations.script");
  const failed = checks.failed ?? [];
  const passed = checks.ran > 0 && failed.length === 0;
  return (
    <div className="flex flex-col gap-1 text-xs" data-testid="script-checks">
      <p className="m-0">
        {passed
          ? t("checks.passed", { count: checks.ran })
          : checks.ran === 0
            ? t("checks.none")
            : t("checks.failed", { count: failed.length, all: checks.ran })}
      </p>
      {!passed && checks.log && <Terminal title={t("checks.log")} text={checks.log} />}
    </div>
  );
}

function TestResult({ v }: { v: AutomationScript }) {
  const t = useTranslations("automations.script");
  const th = useTranslations("automations.history");
  const used = useUsed();
  const test = v.test as
    | { ok?: boolean; log?: string; would?: (Use & { with: string })[]; tests?: Checks | null }
    | null
    | undefined;
  if (!test) {
    return (
      <InfoBadge info={t("untestedInfo")} size="xs" variant="light" color="gray">
        {t("untested")}
      </InfoBadge>
    );
  }
  return (
    <div className="flex flex-col gap-1">
      <InfoBadge
        info={test.ok ? t("testedInfo") : t("testFailedInfo")}
        size="xs"
        variant="light"
        color={test.ok ? "green" : "red"}
      >
        {test.ok ? t("tested") : t("testFailed")}
      </InfoBadge>
      {test.tests && <Checked checks={test.tests} />}
      {test.would && test.would.length > 0 && (
        <div className="mb-1 text-xs" data-testid="script-would">
          <p className="m-0">{t("uses.would")}</p>
          <ul className="m-0 mt-0.5 flex list-disc flex-col gap-1 ps-5">
            {test.would.map((w, i) => (
              <li key={i}>
                {used(w)}
                <code className="block w-fit max-w-full whitespace-pre-wrap break-words text-[11px] text-muted">
                  {w.with}
                </code>
              </li>
            ))}
          </ul>
        </div>
      )}
      {test.log && <Terminal title={th("log")} text={test.log} />}
    </div>
  );
}

/**
 * A version that waits for the person: what it does, the sites it reaches, what it may do
 * without asking, its test and its code, then Approve or Decline. The arrow of Approve lets the next
 * versions run without asking, within this one (ADR-0187). Shown in the chat under the assistant's
 * answer and in the automation's page.
 */
export function ScriptReview({ automationId, inChat = false }: { automationId: string; inChat?: boolean }) {
  const t = useTranslations("automations.script");
  const ta = useTranslations("automations");
  const notify = useNotify();
  const list = useAutomations();
  const versions = useAutomationScripts(automationId);
  const decide = useDecideAutomationScript();
  const openAutomation = useUi((s) => s.openAutomation);
  const a = list.data?.find((x) => x.id === automationId);
  if (!versions.data || !a) return inChat ? null : <ListSkeleton rows={2} />;
  const pending = versions.data.find((v) => v.status === "pending");
  if (!pending) {
    if (!inChat) return null;
    return (
      <div className="flex flex-wrap items-center gap-2 rounded-2xl border border-line bg-bg px-4 py-3 text-sm">
        <span className="words">
          {a.script_version != null
            ? t("approvedLine", { name: a.name, version: a.script_version })
            : t("declinedLine", { name: a.name })}
        </span>
        <Button size="compact-xs" variant="light" onClick={() => openAutomation(a.id)}>
          {t("open")}
        </Button>
      </div>
    );
  }
  const answer = (approve: boolean, always = false) =>
    decide.mutate(
      { id: automationId, versionId: pending.id, approve, always },
      {
        onSuccess: () =>
          notify.saved(!approve ? t("declined") : always ? t("approvedAlways") : t("approved")),
        onError: notify.error,
      },
    );
  return (
    <section
      className="flex shrink-0 flex-col gap-3 rounded-2xl border border-accent/40 bg-bg p-4"
      aria-labelledby={`script-${pending.id}`}
      data-testid="script-review"
      data-decide=""
    >
      <div className="flex flex-wrap items-center gap-2">
        <h3 id={`script-${pending.id}`} className="m-0 flex-1 text-sm font-medium">
          {a.script_version != null
            ? t("newVersionTitle", { name: a.name, version: pending.version })
            : t("reviewTitle", { name: a.name })}
        </h3>
        <InfoBadge info={t("waitingInfo")} size="xs" variant="light" color="yellow">
          {t("waiting")}
        </InfoBadge>
      </div>
      {pending.reason && (
        <div className="rounded-xl bg-surface p-3">
          <h4 className="m-0 text-xs font-semibold">{t("whyNew")}</h4>
          <p className="words m-0 mt-1 text-sm">{pending.reason}</p>
        </div>
      )}
      <p className="m-0 text-sm">{pending.summary}</p>
      <p className="m-0 text-xs text-muted">{describeTrigger(a, ta)}</p>
      <Facts v={pending} />
      <TestResult v={pending} />
      <Program v={pending} />
      {a.script_always && <Notice tone="warn">{t("alwaysStillAsks")}</Notice>}
      <p className="m-0 text-[11px] text-muted">{t("approveHint")}</p>
      <div className="flex flex-wrap gap-2">
        {/* Once it is allowed for the next versions, it is taken back on the page of the automation. */}
        {a.script_always ? (
          <Button size="compact-sm" radius="xl" loading={decide.isPending} onClick={() => answer(true)}>
            {t("approve")}
          </Button>
        ) : (
          <Button.Group>
            <Button size="compact-sm" radius="xl" loading={decide.isPending} onClick={() => answer(true)}>
              {t("approve")}
            </Button>
            <AnswerMenu
              label={t("longer.label")}
              busy={decide.isPending}
              onPick={(value) => answer(true, value === "always")}
              testId="script-longer"
              position="bottom-start"
              answers={[
                {
                  value: "once",
                  icon: IconCheck,
                  name: t("longer.once"),
                  about: t("longer.onceAbout"),
                },
                {
                  value: "always",
                  icon: IconInfinity,
                  name: t("longer.always"),
                  about: t("longer.alwaysAbout"),
                },
              ]}
            />
          </Button.Group>
        )}
        <Button
          size="compact-sm"
          radius="xl"
          variant="default"
          disabled={decide.isPending}
          onClick={() => answer(false)}
        >
          {t("decline")}
        </Button>
      </div>
    </section>
  );
}

/** The frequency of a script automation: every few minutes, or a simple schedule. */
function ScheduleModal({ automation: a, onClose }: { automation: Automation; onClose: () => void }) {
  const t = useTranslations("automations");
  const notify = useNotify();
  const save = useSetAutomationSchedule();
  const minutes = /^\*\/(\d+) \* \* \* \*$/.exec(a.schedule ?? "");
  const initial = a.schedule_kind === "rrule" && a.schedule ? fromRrule(a.schedule) : null;
  const [mode, setMode] = useState<"minutes" | "simple">(minutes ? "minutes" : "simple");
  const [every, setEvery] = useState(minutes ? Number(minutes[1]) : 15);
  const [simple, setSimple] = useState<Simple>(initial ?? DEFAULT_SIMPLE);
  const submit = () =>
    save.mutate(
      mode === "minutes"
        ? { id: a.id, schedule_kind: "cron", schedule: `*/${every} * * * *` }
        : { id: a.id, schedule_kind: "rrule", schedule: toRrule(simple) },
      {
        onSuccess: () => {
          notify.saved();
          onClose();
        },
        onError: notify.error,
      },
    );
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <SegmentedControl
        size="xs"
        value={mode}
        onChange={(v) => setMode(v as typeof mode)}
        data={[
          { value: "minutes", label: t("schedule.minutes") },
          { value: "simple", label: t("schedule.calendar") },
        ]}
      />
      {mode === "minutes" ? (
        <NumberInput
          size="xs"
          label={t("schedule.everyMinutes")}
          description={t("schedule.minimum")}
          min={5}
          max={59}
          allowDecimal={false}
          value={every}
          onChange={(v) => setEvery(Math.min(59, Math.max(5, Number(v) || 5)))}
        />
      ) : (
        <SimpleBuilder
          simple={simple}
          onChange={setSimple}
          onFreq={(freq) =>
            setSimple(
              freq === "hourly"
                ? { freq, interval: 1, minute: 0 }
                : freq === "weekly"
                  ? { freq, interval: 1, time: "09:00", days: ["MO"] }
                  : freq === "monthly"
                    ? { freq, interval: 1, time: "09:00", day: 1 }
                    : { freq, interval: 1, time: "09:00" },
            )
          }
        />
      )}
      <FormActions onCancel={onClose}>
        <Button type="submit" loading={save.isPending}>
          {t("schedule.save")}
        </Button>
      </FormActions>
    </form>
  );
}

/** The page of a script automation: what it does, when, its program and its review. */
export function ScriptAutomation({
  automation: a,
  onClose,
}: {
  automation: Automation;
  onClose: () => void;
}) {
  const t = useTranslations("automations");
  const format = useFormatter();
  const notify = useNotify();
  const versions = useAutomationScripts(a.id);
  const paused = useSetAutomationPaused();
  const always = useSetAutomationScriptAlways();
  const past = useSetAutomationPastLimits();
  const run = useRunAutomation();
  const remove = useDeleteAutomation();
  const [editing, setEditing] = useState(false);
  const active = a.status === "active";
  const config = a.action_config as { past_limits?: boolean; rules?: string };
  const approved = versions.data?.find((v) => v.status === "approved");
  const runReason = !active ? t("runPaused") : a.script_version == null ? t("script.runNotApproved") : null;
  return (
    <>
      <Card
        id="automation-script"
        title={a.name}
        intro={a.goal ?? undefined}
        actions={
          <>
            <Tooltip label={t("backToList")}>
              <ActionIcon variant="subtle" color="gray" aria-label={t("backToList")} onClick={onClose}>
                <IconArrowLeft size={16} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
            <Switch
              size="sm"
              color="accent"
              checked={active}
              disabled={paused.isPending}
              label={active ? t("on") : t("paused")}
              aria-label={active ? t("pause", { name: a.name }) : t("resume", { name: a.name })}
              onChange={() => paused.mutate({ id: a.id, paused: active }, { onError: notify.error })}
            />
            <DisabledReason reason={runReason}>
              <Button
                size="compact-sm"
                variant="light"
                leftSection={<IconPlayerPlay size={14} aria-hidden="true" />}
                disabled={runReason !== null}
                loading={run.isPending}
                onClick={() =>
                  run.mutate(a.id, { onSuccess: () => notify.saved(t("queued")), onError: notify.error })
                }
              >
                {t("runNow")}
              </Button>
            </DisabledReason>
            <Tooltip label={t("delete")}>
              <ActionIcon
                variant="subtle"
                color="gray"
                aria-label={t("deleteNamed", { name: a.name })}
                data-does={t("delete")}
                loading={remove.isPending}
                onClick={async () => {
                  if (
                    await confirmAction({
                      message: t("deleteConfirm", { name: a.name }),
                      confirmLabel: t("delete"),
                    })
                  ) {
                    remove.mutate(a.id, { onSuccess: onClose, onError: notify.error });
                  }
                }}
              >
                <IconTrash size={16} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </>
        }
      >
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
          <span>{describeTrigger(a, t)}</span>
          {a.trigger === "schedule" && (
            <Button size="compact-xs" variant="default" onClick={() => setEditing(true)}>
              {t("schedule.change")}
            </Button>
          )}
          {active && a.next_run_at && a.script_version != null && (
            <span className="text-xs text-muted">
              {t("nextRun", {
                when: format.dateTime(new Date(a.next_run_at), {
                  dateStyle: "medium",
                  timeStyle: "short",
                  timeZone: a.timezone,
                }),
              })}
            </span>
          )}
        </div>
        {approved ? (
          <div className="flex flex-col gap-3 rounded-xl border border-line bg-surface/40 p-3">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-sm font-medium">
                {t("script.version", { version: approved.version })}
              </span>
              <InfoBadge info={t("script.runsInfo")} size="xs" variant="light" color="green">
                {t("script.runs")}
              </InfoBadge>
            </div>
            <p className="m-0 text-sm">{approved.summary}</p>
            <Facts v={approved} />
            <Program v={approved} />
            <Switch
              size="sm"
              color="accent"
              checked={a.script_always}
              disabled={always.isPending}
              label={t("script.always")}
              description={t("script.alwaysAbout")}
              onChange={(e) =>
                always.mutate(
                  { id: a.id, always: e.currentTarget.checked },
                  { onSuccess: () => notify.saved(), onError: notify.error },
                )
              }
            />
            {approved.max_wakes_per_day > 0 && (
              <>
                <PastLimits
                  on={config.past_limits !== false}
                  busy={past.isPending}
                  onChange={(on) =>
                    past.mutate({ id: a.id, on }, { onSuccess: () => notify.saved(), onError: notify.error })
                  }
                />
                {/* Changed in a conversation meanwhile: what is written there now. */}
                <Rules key={config.rules} id={a.id} rules={config.rules ?? ""} />
              </>
            )}
          </div>
        ) : (
          !a.script_pending && <p className="m-0 text-xs text-muted">{t("script.nothingApproved")}</p>
        )}
      </Card>
      <ScriptReview automationId={a.id} />
      <FormModal
        opened={editing}
        onClose={() => setEditing(false)}
        title={t("schedule.title", { name: a.name })}
      >
        <ScheduleModal automation={a} onClose={() => setEditing(false)} />
      </FormModal>
    </>
  );
}
