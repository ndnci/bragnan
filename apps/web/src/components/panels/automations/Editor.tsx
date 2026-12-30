"use client";

import {
  Button,
  Chip,
  CopyButton,
  NumberInput,
  SegmentedControl,
  Switch,
  TagsInput,
  Textarea,
  TextInput,
} from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconCheck, IconCopy, IconEye, IconKey } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { Notice } from "@/components/Notice";
import {
  useBudgets,
  useGithubRepositories,
  usePreviewAutomation,
  useRotateWebhookSecret,
  useSaveAutomation,
  useTaskLists,
  type Automation,
  type AutomationDefinition,
  type AutomationPreview,
} from "@/lib/api";
import { useOffered } from "@/lib/access";
import { fieldErrors } from "@/lib/errors";
import { MICROS, toMicros } from "@bragnan/client/money";
import { DEFAULT_SIMPLE, fromRrule, toRrule, WEEKDAYS, type Simple, type Weekday } from "@/lib/schedule";
import { useTimeZone, zonedParts, zonedToIso } from "@/lib/zoned";
import { SubmitButton, Explained } from "../../Explain";
import { Card, useNotify } from "../ui";
import { DateTimeField, TimeField } from "../../DateField";
import { Select } from "../../Select";
import { PriorityIcon } from "../tasks/meta";
import { TimeZoneSelect } from "../../TimeZoneSelect";
import { PastLimits } from "./PastLimits";
import { ServiceEvent, useServiceEvent } from "./ServiceEvent";
import { followedFilter, ROW_ADDED, TableTrigger, VALUE_SET, type Followed } from "./TableTrigger";

type Trigger = AutomationDefinition["trigger"];
type Action = AutomationDefinition["action"];
const TRIGGERS: Trigger[] = ["schedule", "once", "event", "webhook", "manual"];
const ACTIONS: Action[] = ["agent_run", "create_task", "notify"];
const EVENTS = [
  "task.created",
  "task.completed",
  "task.assigned",
  "github.push",
  "github.pull_request",
  "github.issue",
  "github.comment",
  "mcp.event",
  "words.said",
  ROW_ADDED,
  VALUE_SET,
] as const;
/** Words of one rule (`MAX_WORDS` and `MAX_CHARS` of `crates/automations/src/words.rs`). */
const MAX_WORDS = 20;
/** What GitHub says happened, per event (the `action` of its delivery); a push has none. */
const GITHUB_ACTIONS: Record<string, readonly string[]> = {
  "github.pull_request": [
    "opened",
    "closed",
    "reopened",
    "synchronize",
    "ready_for_review",
    "review_requested",
  ],
  "github.issue": ["opened", "closed", "reopened", "assigned", "labeled"],
  "github.comment": ["created", "edited"],
};

const str = (v: unknown) => (typeof v === "string" ? v : "");
const num = (v: unknown, d: number) => (typeof v === "number" ? v : d);

/** Creates or edits an automation, with a dry run of its next occurrences. A new one may start from another, which stays as it is. */
export function AutomationEditor({
  automation,
  from,
  onDone,
  onClose,
  onDuplicate,
}: {
  automation: Automation | null;
  from?: Automation | null;
  onDone: (id: string) => void;
  onClose: () => void;
  onDuplicate: (automation: Automation) => void;
}) {
  const t = useTranslations("automations");
  const tc = useTranslations();
  const tr = useTranslations("rightClick");
  const tips = useTranslations("tips");
  const format = useFormatter();
  const notify = useNotify();
  const userTz = useTimeZone();
  const lists = useTaskLists();
  const budgets = useBudgets();
  const save = useSaveAutomation();
  const preview = usePreviewAutomation();
  const a = automation ?? from ?? null;
  const cfg = (a?.action_config ?? {}) as Record<string, unknown>;

  const [name, setName] = useState(
    from ? tr("copyName", { name: from.name }).slice(0, 120) : (automation?.name ?? ""),
  );
  const [goal, setGoal] = useState(a?.goal ?? "");
  const [trigger, setTrigger] = useState<Trigger>(a?.trigger ?? "schedule");
  const parsed = a?.schedule_kind === "rrule" && a.schedule ? fromRrule(a.schedule) : null;
  const [mode, setMode] = useState<"simple" | "advanced">(a?.schedule && !parsed ? "advanced" : "simple");
  const [simple, setSimple] = useState<Simple>(parsed ?? DEFAULT_SIMPLE);
  const [kind, setKind] = useState<string>(a?.schedule_kind ?? "cron");
  const [rule, setRule] = useState(a?.schedule && !parsed ? a.schedule : "");
  const [tz, setTz] = useState(a?.timezone ?? userTz);
  const runAt = a?.run_at ? zonedParts(a.run_at, a.timezone) : null;
  const [onceDate, setOnceDate] = useState(runAt?.date ?? "");
  const [onceTime, setOnceTime] = useState(runAt?.time ?? "09:00");
  const [eventKind, setEventKind] = useState<string>(a?.event_kind ?? "task.completed");
  const filter = (a?.event_filter ?? {}) as Record<string, unknown>;
  const [eventPriority, setEventPriority] = useState<string>(
    typeof filter.priority === "number" ? String(filter.priority) : "any",
  );
  const [eventRepository, setEventRepository] = useState<string>(str(filter.repository) || "any");
  const [eventAction, setEventAction] = useState<string>(str(filter.action) || "any");
  const [words, setWords] = useState<string[]>(Array.isArray(filter.words) ? (filter.words as string[]) : []);
  const [onceADay, setOnceADay] = useState(filter.once_a_day !== false);
  const onWords = eventKind === "words.said";
  const github = eventKind.startsWith("github.");
  const inService = trigger === "event" && eventKind === "mcp.event";
  const service = useServiceEvent(a, inService);
  const repositories = useGithubRepositories(trigger === "event" && github);
  const [followed, setFollowed] = useState<Followed>({
    table_id: str(filter.table_id),
    field: str(filter.field),
    value: str(filter.value),
  });
  const inTable = eventKind.startsWith("table.");
  const tables = useOffered("tables");
  const [action, setAction] = useState<Action>(a?.action ?? "create_task");
  const [prompt, setPrompt] = useState(str(cfg.prompt));
  const [onlyNew, setOnlyNew] = useState(cfg.only_new === true);
  const [pastLimits, setPastLimits] = useState(cfg.past_limits !== false);
  const [title, setTitle] = useState(str(cfg.title));
  const [body, setBody] = useState(str(cfg.body) || str(cfg.notes));
  const [priority, setPriority] = useState(String(num(cfg.priority, action === "notify" ? 0 : 0)));
  const [notifyPriority, setNotifyPriority] = useState(str(cfg.priority) || "normal");
  const [dueIn, setDueIn] = useState<number | string>(
    typeof cfg.due_in_days === "number" ? cfg.due_in_days : "",
  );
  const [listId, setListId] = useState<string>(str(cfg.list_id));
  const [options, setOptions] = useState(false);
  const [concurrency, setConcurrency] = useState<string>(a?.concurrency ?? "skip");
  const [catchUp, setCatchUp] = useState<string>(a?.catch_up ?? "latest");
  const [attempts, setAttempts] = useState<number | string>(a?.max_attempts ?? 2);
  const [budget, setBudget] = useState<string>(
    a?.monthly_budget_micros != null ? String(a.monthly_budget_micros / MICROS) : "",
  );
  const [shown, setShown] = useState<AutomationPreview | null>(null);
  const [error, setError] = useState<unknown>(null);
  const errs = fieldErrors(error, tc);

  const definition = (): AutomationDefinition => {
    const config: Record<string, unknown> =
      action === "agent_run"
        ? { prompt, ...(onlyNew ? { only_new: true } : {}), ...(pastLimits ? {} : { past_limits: false }) }
        : action === "create_task"
          ? {
              title,
              ...(body.trim() ? { notes: body } : {}),
              ...(Number(priority) > 0 ? { priority: Number(priority) } : {}),
              ...(dueIn !== "" ? { due_in_days: Number(dueIn) } : {}),
              ...(listId ? { list_id: listId } : {}),
            }
          : { title, ...(body.trim() ? { body } : {}), priority: notifyPriority };
    return {
      name,
      goal: goal.trim() || null,
      trigger,
      schedule_kind: trigger === "schedule" ? (mode === "simple" ? "rrule" : kind) : null,
      schedule: trigger === "schedule" ? (mode === "simple" ? toRrule(simple) : rule) : null,
      timezone: tz,
      run_at: trigger === "once" && onceDate ? zonedToIso(onceDate, onceTime || "00:00", tz) : null,
      event_kind: trigger === "event" ? eventKind : null,
      event_filter: (trigger !== "event"
        ? {}
        : inService
          ? service.filter
          : inTable
            ? followedFilter(eventKind, followed)
            : github
              ? {
                  ...(eventRepository !== "any" ? { repository: eventRepository } : {}),
                  ...(eventAction !== "any" && GITHUB_ACTIONS[eventKind] ? { action: eventAction } : {}),
                }
              : onWords
                ? { words, once_a_day: onceADay }
                : eventPriority !== "any"
                  ? { priority: Number(eventPriority) }
                  : {}) as AutomationDefinition["event_filter"],
      action,
      action_config: config as AutomationDefinition["action_config"],
      concurrency: concurrency as AutomationDefinition["concurrency"],
      catch_up: catchUp as AutomationDefinition["catch_up"],
      max_attempts: Number(attempts) || null,
      monthly_budget_micros: action === "agent_run" && budget.trim() ? toMicros(budget) : null,
    };
  };

  /** Whether the service and what happens in it are chosen; says what is missing otherwise. */
  const isChosen = () => {
    if (!inService || service.ready) return true;
    service.check();
    return false;
  };

  const runPreview = () => {
    setError(null);
    if (!isChosen()) return;
    preview.mutate(definition(), {
      onSuccess: setShown,
      onError: (e) => {
        setShown(null);
        setError(e);
        if (!Object.keys(fieldErrors(e, tc)).length) notify.error(e);
      },
    });
  };

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!isChosen()) return;
    save.mutate(
      { id: automation?.id ?? null, body: definition() },
      {
        onSuccess: (saved) => {
          notify.saved();
          onDone(saved.id);
        },
        onError: (err) => {
          setError(err);
          if (!Object.keys(fieldErrors(err, tc)).length) notify.error(err);
        },
      },
    );
  };

  const setSimpleFreq = (freq: Simple["freq"]) =>
    setSimple((s) => {
      const time = "time" in s ? s.time : "09:00";
      if (freq === "hourly") return { freq, interval: 1, minute: 0 };
      if (freq === "daily") return { freq, interval: 1, time };
      if (freq === "weekly") return { freq, interval: 1, time, days: ["MO"] };
      return { freq, interval: 1, time, day: 1 };
    });

  return (
    <Card
      id="automation-editor"
      title={automation ? t("editTitle", { name: automation.name }) : t("newTitle")}
      actions={
        <>
          {automation && (
            <Explained info={tips("automationDuplicate")}>
              <Button
                size="compact-sm"
                variant="default"
                leftSection={<IconCopy size={14} aria-hidden="true" />}
                onClick={() => onDuplicate(automation)}
              >
                {tr("duplicate")}
              </Button>
            </Explained>
          )}
          <Button size="compact-sm" variant="default" onClick={onClose}>
            {t("backToList")}
          </Button>
        </>
      }
    >
      {/* What is missing is said beside its field, in the language of the app: not by the browser. */}
      <form noValidate className="flex flex-col gap-4" onSubmit={submit}>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <TextInput
            size="xs"
            label={t("fields.name")}
            required
            maxLength={120}
            value={name}
            error={errs.name}
            onChange={(e) => setName(e.currentTarget.value)}
          />
          <TextInput
            size="xs"
            label={t("fields.goal")}
            description={t("fields.goalHelp")}
            maxLength={1000}
            value={goal}
            error={errs.goal}
            onChange={(e) => setGoal(e.currentTarget.value)}
          />
        </div>

        <fieldset className="m-0 flex min-w-0 flex-col gap-3 border-0 p-0">
          <legend className="mb-2 p-0 text-xs font-semibold">{t("fields.when")}</legend>
          <SegmentedControl
            size="xs"
            value={trigger}
            onChange={(v) => setTrigger(v as Trigger)}
            aria-label={t("fields.when")}
            data={TRIGGERS.map((v) => ({ value: v, label: t(`triggers.${v}`) }))}
          />

          {trigger === "schedule" && (
            <div className="flex flex-col gap-3">
              <SegmentedControl
                size="xs"
                className="self-start"
                value={mode}
                onChange={(v) => setMode(v as "simple" | "advanced")}
                aria-label={t("fields.scheduleMode")}
                data={[
                  { value: "simple", label: t("modes.simple") },
                  { value: "advanced", label: t("modes.advanced") },
                ]}
              />
              {mode === "simple" ? (
                <SimpleBuilder simple={simple} onChange={setSimple} onFreq={setSimpleFreq} />
              ) : (
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-[160px_1fr]">
                  <Select
                    size="xs"
                    label={t("fields.syntax")}
                    data={[
                      { value: "cron", label: "cron" },
                      { value: "rrule", label: "RRULE" },
                    ]}
                    value={kind}
                    allowDeselect={false}
                    onChange={(v) => setKind(v ?? "cron")}
                  />
                  <TextInput
                    size="xs"
                    label={t("fields.rule")}
                    description={kind === "cron" ? t("fields.cronHelp") : t("fields.rruleHelp")}
                    classNames={{ input: "font-mono" }}
                    maxLength={500}
                    value={rule}
                    error={errs.schedule}
                    onChange={(e) => setRule(e.currentTarget.value)}
                  />
                </div>
              )}
              {mode === "simple" && errs.schedule && <Notice role="alert">{errs.schedule}</Notice>}
            </div>
          )}

          {trigger === "once" && (
            <DateTimeField
              className="sm:max-w-md"
              size="xs"
              label={t("fields.date")}
              date={onceDate}
              time={onceTime}
              near
              error={errs.run_at}
              onChange={(date, time) => {
                setOnceDate(date);
                setOnceTime(time);
              }}
            />
          )}

          {trigger === "event" && (
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <Select
                size="xs"
                label={t("fields.event")}
                data={EVENTS.filter((v) => tables || v === eventKind || !v.startsWith("table.")).map((v) => ({
                  value: v,
                  label: t(`events.${v.replace(".", "_")}`),
                }))}
                value={eventKind}
                allowDeselect={false}
                error={errs.event_kind}
                onChange={(v) => {
                  setEventKind(v ?? "task.completed");
                  setEventAction("any");
                }}
              />
              {inService || onWords ? null : inTable ? (
                <TableTrigger kind={eventKind} followed={followed} errors={errs} onChange={setFollowed} />
              ) : !github ? (
                <Select
                  size="xs"
                  label={t("fields.eventPriority")}
                  data={[
                    { value: "any", label: t("anyPriority") },
                    ...[0, 1, 2, 3, 4].map((p) => ({
                      value: String(p),
                      label: tc(`tasks.priorities.${p}`),
                      icon: <PriorityIcon priority={p} />,
                    })),
                  ]}
                  value={eventPriority}
                  allowDeselect={false}
                  error={errs.event_filter}
                  onChange={(v) => setEventPriority(v ?? "any")}
                />
              ) : (
                <Select
                  size="xs"
                  label={t("fields.repository")}
                  data={[
                    { value: "any", label: t("anyRepository") },
                    ...(eventRepository !== "any" &&
                    !repositories.data?.some((r) => r.full_name === eventRepository)
                      ? [{ value: eventRepository, label: eventRepository }]
                      : []),
                    ...(repositories.data ?? []).map((r) => ({ value: r.full_name, label: r.full_name })),
                  ]}
                  value={eventRepository}
                  allowDeselect={false}
                  error={errs.event_filter}
                  description={repositories.isError ? t("githubNotConnected") : undefined}
                  onChange={(v) => setEventRepository(v ?? "any")}
                />
              )}
              {github && GITHUB_ACTIONS[eventKind] && (
                <Select
                  size="xs"
                  label={t("fields.githubAction")}
                  data={[
                    { value: "any", label: t("anyAction") },
                    ...GITHUB_ACTIONS[eventKind].map((v) => ({ value: v, label: t(`githubActions.${v}`) })),
                  ]}
                  value={eventAction}
                  allowDeselect={false}
                  onChange={(v) => setEventAction(v ?? "any")}
                />
              )}
            </div>
          )}

          {trigger === "event" && onWords && (
            <div className="flex flex-col gap-3">
              <TagsInput
                size="xs"
                label={t("fields.words")}
                description={t("fields.wordsHelp")}
                placeholder={words.length === 0 ? t("fields.wordsPlaceholder") : undefined}
                maxTags={MAX_WORDS}
                acceptValueOnBlur
                splitChars={[",", ";"]}
                value={words}
                error={errs["event_filter.words"]}
                onChange={setWords}
              />
              <Switch
                size="xs"
                color="accent"
                label={t("fields.onceADay")}
                checked={onceADay}
                onChange={(e) => setOnceADay(e.currentTarget.checked)}
              />
            </div>
          )}

          {inService && <ServiceEvent of={service} follows={automation?.follows} />}

          {trigger === "webhook" && <p className="m-0 text-xs text-muted">{t("webhook.intro")}</p>}
          {trigger === "manual" && <p className="m-0 text-xs text-muted">{t("manualIntro")}</p>}

          {(trigger === "schedule" || trigger === "once") && (
            <TimeZoneSelect
              size="xs"
              className="sm:max-w-sm"
              label={t("fields.timezone")}
              value={tz}
              error={errs.timezone}
              onChange={setTz}
            />
          )}
        </fieldset>

        <fieldset className="m-0 flex min-w-0 flex-col gap-3 border-0 p-0">
          <legend className="mb-2 p-0 text-xs font-semibold">{t("fields.what")}</legend>
          <SegmentedControl
            size="xs"
            className="self-start"
            value={action}
            onChange={(v) => setAction(v as Action)}
            aria-label={t("fields.what")}
            data={ACTIONS.map((v) => ({ value: v, label: t(`actions.${v}`) }))}
          />
          {action === "agent_run" ? (
            <>
              <Textarea
                size="xs"
                autosize
                minRows={3}
                maxRows={10}
                label={t("fields.prompt")}
                description={t("fields.promptHelp")}
                maxLength={20000}
                value={prompt}
                error={errs["action_config.prompt"]}
                onChange={(e) => setPrompt(e.currentTarget.value)}
              />
              <Switch
                size="xs"
                color="accent"
                label={t("fields.onlyNew")}
                description={t("fields.onlyNewHelp")}
                checked={onlyNew}
                onChange={(e) => setOnlyNew(e.currentTarget.checked)}
              />
              <PastLimits size="xs" on={pastLimits} onChange={setPastLimits} />
            </>
          ) : (
            <>
              <TextInput
                size="xs"
                label={t("fields.title")}
                description={
                  [
                    action === "create_task" && t("fields.titleHelp"),
                    trigger === "event" && inTable && t("fields.rowHelp"),
                  ]
                    .filter(Boolean)
                    .join(" ") || undefined
                }
                maxLength={300}
                value={title}
                error={errs["action_config.title"]}
                onChange={(e) => setTitle(e.currentTarget.value)}
              />
              <Textarea
                size="xs"
                autosize
                minRows={2}
                maxRows={8}
                label={action === "create_task" ? t("fields.notes") : t("fields.body")}
                value={body}
                error={errs["action_config.notes"] ?? errs["action_config.body"]}
                onChange={(e) => setBody(e.currentTarget.value)}
              />
              {action === "create_task" ? (
                <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
                  <Select
                    size="xs"
                    label={t("fields.priority")}
                    data={[0, 1, 2, 3, 4].map((p) => ({
                      value: String(p),
                      label: tc(`tasks.priorities.${p}`),
                      icon: <PriorityIcon priority={p} />,
                    }))}
                    value={priority}
                    allowDeselect={false}
                    error={errs["action_config.priority"]}
                    onChange={(v) => setPriority(v ?? "0")}
                  />
                  <NumberInput
                    size="xs"
                    label={t("fields.dueIn")}
                    min={0}
                    max={365}
                    allowDecimal={false}
                    value={dueIn}
                    error={errs["action_config.due_in_days"]}
                    onChange={setDueIn}
                  />
                  <Select
                    size="xs"
                    label={t("fields.list")}
                    data={[
                      { value: "", label: tc("tasks.places.inbox") },
                      ...(lists.data ?? []).map((l) => ({ value: l.id, label: l.name })),
                    ]}
                    value={listId}
                    allowDeselect={false}
                    error={errs["action_config.list_id"]}
                    onChange={(v) => setListId(v ?? "")}
                  />
                </div>
              ) : (
                <Select
                  size="xs"
                  className="sm:max-w-xs"
                  label={t("fields.priority")}
                  data={["low", "normal", "high"].map((p) => ({
                    value: p,
                    label: t(`notifyPriorities.${p}`),
                  }))}
                  value={notifyPriority}
                  allowDeselect={false}
                  error={errs["action_config.priority"]}
                  onChange={(v) => setNotifyPriority(v ?? "normal")}
                />
              )}
            </>
          )}
        </fieldset>

        <Switch
          size="xs"
          color="accent"
          label={t("moreOptions")}
          checked={options}
          onChange={(e) => setOptions(e.currentTarget.checked)}
        />
        {options && (
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <Select
              size="xs"
              label={t("fields.concurrency")}
              data={["skip", "queue", "parallel"].map((v) => ({ value: v, label: t(`concurrency.${v}`) }))}
              value={concurrency}
              allowDeselect={false}
              onChange={(v) => setConcurrency(v ?? "skip")}
            />
            <Select
              size="xs"
              label={t("fields.catchUp")}
              data={["skip", "latest", "all"].map((v) => ({ value: v, label: t(`catchUp.${v}`) }))}
              value={catchUp}
              allowDeselect={false}
              onChange={(v) => setCatchUp(v ?? "latest")}
            />
            <NumberInput
              size="xs"
              label={t("fields.attempts")}
              min={1}
              max={5}
              allowDecimal={false}
              value={attempts}
              error={errs.max_attempts}
              onChange={setAttempts}
            />
            {action === "agent_run" && (
              <TextInput
                size="xs"
                inputMode="decimal"
                label={t("fields.budget", { currency: budgets.data?.currency ?? "" })}
                description={t("fields.budgetHelp")}
                value={budget}
                error={errs.monthly_budget_micros}
                onChange={(e) => setBudget(e.currentTarget.value)}
              />
            )}
          </div>
        )}

        {shown && (
          <Alert color="accent" variant="light" title={t("preview.title")}>
            {shown.next_runs.length === 0 ? (
              <p className="m-0 text-xs">{t("preview.none")}</p>
            ) : (
              <ol className="m-0 flex list-decimal flex-col gap-1 ps-4 text-xs">
                {shown.next_runs.map((r) => (
                  <li key={r}>
                    {format.dateTime(new Date(r), {
                      dateStyle: "full",
                      timeStyle: "short",
                      timeZone: shown.timezone,
                    })}
                  </li>
                ))}
              </ol>
            )}
            {typeof shown.action.title === "string" && (
              <p className="m-0 mt-2 text-xs">{t("preview.taskTitle", { title: shown.action.title })}</p>
            )}
          </Alert>
        )}

        <div className="flex flex-wrap justify-end gap-2">
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconEye size={14} aria-hidden="true" />}
            loading={preview.isPending}
            onClick={runPreview}
          >
            {t("preview.button")}
          </Button>
          <SubmitButton size="compact-sm" loading={save.isPending} disabled={!name.trim()}>
            {a ? tc("common.save") : t("create")}
          </SubmitButton>
        </div>
      </form>
      {automation?.trigger === "webhook" && <WebhookSecret automation={automation} />}
    </Card>
  );
}

/** The simple schedule editor (also used to change a script automation's frequency). */
export function SimpleBuilder({
  simple: s,
  onChange,
  onFreq,
}: {
  simple: Simple;
  onChange: (s: Simple) => void;
  onFreq: (f: Simple["freq"]) => void;
}) {
  const t = useTranslations("automations");
  return (
    <div className="flex flex-col gap-3">
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <Select
          size="xs"
          label={t("fields.repeat")}
          data={(["hourly", "daily", "weekly", "monthly"] as const).map((v) => ({
            value: v,
            label: t(`freq.${v}`),
          }))}
          value={s.freq}
          allowDeselect={false}
          onChange={(v) => v && onFreq(v as Simple["freq"])}
        />
        <NumberInput
          size="xs"
          label={t("fields.every")}
          min={1}
          max={1000}
          allowDecimal={false}
          value={s.interval}
          onChange={(v) => onChange({ ...s, interval: Math.max(1, Number(v) || 1) })}
        />
        {s.freq === "hourly" ? (
          <NumberInput
            size="xs"
            label={t("fields.minute")}
            min={0}
            max={59}
            allowDecimal={false}
            value={s.minute}
            onChange={(v) => onChange({ ...s, minute: Math.min(59, Math.max(0, Number(v) || 0)) })}
          />
        ) : (
          <TimeField
            size="xs"
            label={t("fields.time")}
            value={s.time}
            onChange={(time) => onChange({ ...s, time })}
          />
        )}
        {s.freq === "monthly" && (
          <NumberInput
            size="xs"
            label={t("fields.dayOfMonth")}
            description={t("fields.dayOfMonthHelp")}
            min={1}
            max={31}
            allowDecimal={false}
            value={s.day}
            onChange={(v) => onChange({ ...s, day: Math.min(31, Math.max(1, Number(v) || 1)) })}
          />
        )}
      </div>
      {s.freq === "weekly" && (
        <Chip.Group multiple value={s.days} onChange={(v) => onChange({ ...s, days: v as Weekday[] })}>
          <div className="flex flex-wrap gap-2" role="group" aria-label={t("fields.days")}>
            {WEEKDAYS.map((d) => (
              <Chip key={d} value={d} size="xs" color="accent">
                {t(`weekdays.${d}`)}
              </Chip>
            ))}
          </div>
        </Chip.Group>
      )}
    </div>
  );
}

function WebhookSecret({ automation: a }: { automation: Automation }) {
  const tips = useTranslations("tips");
  const t = useTranslations("automations.webhook");
  const notify = useNotify();
  const rotate = useRotateWebhookSecret();
  const [secret, setSecret] = useState<{ secret: string; url: string } | null>(null);
  return (
    <div className="flex flex-col gap-3 border-t border-line pt-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <h4 className="m-0 text-sm font-semibold">{t("title")}</h4>
          <p className="m-0 mt-1 text-xs text-muted">
            {a.has_webhook_secret ? t("hasSecret") : t("noSecret")}
          </p>
        </div>
        <Explained info={tips(a.has_webhook_secret ? "secret.rotate" : "secret.create")}>
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconKey size={14} aria-hidden="true" />}
            loading={rotate.isPending}
            onClick={async () => {
              if (
                a.has_webhook_secret &&
                !(await confirmAction({ message: t("rotateConfirm"), confirmLabel: t("rotate") }))
              )
                return;
              rotate.mutate(a.id, { onSuccess: setSecret, onError: notify.error });
            }}
          >
            {a.has_webhook_secret ? t("rotate") : t("create")}
          </Button>
        </Explained>
      </div>
      {secret && (
        <Alert color="yellow" variant="light" title={t("shownOnce")}>
          <div className="flex flex-col gap-2 text-xs">
            <Field label={t("url")} value={secret.url} />
            <Field label={t("secret")} value={secret.secret} />
            <p className="m-0">{t("howTo")}</p>
          </div>
        </Alert>
      )}
    </div>
  );
}

function Field({ label, value }: { label: string; value: string }) {
  const t = useTranslations("automations.webhook");
  return (
    <div className="flex items-center gap-2">
      <span className="w-16 shrink-0 font-semibold">{label}</span>
      <code className="min-w-0 flex-1 break-all rounded-md bg-surface px-2 py-1">{value}</code>
      <CopyButton value={value}>
        {({ copied, copy }) => (
          <Button
            size="compact-xs"
            variant="default"
            aria-label={t("copy", { what: label })}
            leftSection={copied ? <IconCheck size={12} /> : <IconCopy size={12} />}
            onClick={copy}
          >
            {copied ? t("copied") : t("copyShort")}
          </Button>
        )}
      </CopyButton>
    </div>
  );
}
