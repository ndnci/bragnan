"use client";

import type { Schemas } from "@bragnan/sdk";
import {
  ActionIcon,
  Anchor,
  Button,
  ColorSwatch,
  Input,
  Loader,
  NumberInput,
  Slider,
  Switch,
  Textarea,
  TextInput,
  Tooltip,
} from "@mantine/core";
import {
  IconBell,
  IconCopy,
  IconExternalLink,
  IconInbox,
  IconLink,
  IconLock,
  IconPlus,
  IconRepeat,
  IconRobot,
  IconTrash,
  IconX,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useAddDependency,
  useAddReminder,
  useAddTaskLink,
  useAssignables,
  useCreateTask,
  useMe,
  useRemoveDependency,
  useRemoveReminder,
  useRemoveTaskLink,
  useTask,
  useTaskEvents,
  useTaskLabels,
  useTaskLists,
  useTasks,
  useUpdateTask,
  type TaskInput,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { useTimeZone, zonedParts, zonedToIso } from "@/lib/zoned";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { DateTimeField } from "../../DateField";
import { DisabledReason, Explained, InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, Empty, PanelSkeleton, useNotify } from "../ui";
import { NewLabel, NewList } from "./ListsManager";
import { mantineColor, PriorityIcon, REPEATS, type Repeat, StatusIcon, STATUSES } from "./meta";
import { TaskRow } from "./TaskRows";
import { TaskWork, useBegunAlone } from "./TaskWork";
import { useAskDeleteTask, useDuplicateTask } from "./useTaskActs";
import { KeptForm, useUnsaved } from "../../KeptForm";
import { MultiSelect, Select } from "../../Select";

type Detail = Schemas["TaskDetail"];

/** The editor of one task: fields, subtasks, dependencies, links, reminders and history. */
export function TaskEditor({
  id,
  onClose,
  onOpen,
}: {
  id: string;
  onClose: () => void;
  onOpen: (id: string) => void;
}) {
  const t = useTranslations("tasks");
  const tc = useTranslations("common");
  const task = useTask(id);
  if (task.isError) {
    return (
      <Card id="task-editor-title" title={t("editor.missing")}>
        <Button size="compact-sm" variant="default" onClick={onClose}>
          {tc("close")}
        </Button>
      </Card>
    );
  }
  if (!task.data) return <PanelSkeleton />;
  // Remount when another task opens, so nothing typed for one task stays for the next.
  return <Editor key={task.data.id} detail={task.data} onClose={onClose} onOpen={onOpen} />;
}

function Editor({
  detail: d,
  onClose,
  onOpen,
}: {
  detail: Detail;
  onClose: () => void;
  onOpen: (id: string) => void;
}) {
  const t = useTranslations("tasks");
  const tc = useTranslations("common");
  const tr = useTranslations("rightClick");
  const tips = useTranslations("tips");
  const { ask, deleting } = useAskDeleteTask();
  const { duplicate, duplicating } = useDuplicateTask();
  return (
    <Card
      id="task-editor-title"
      title={d.title}
      intro={!d.can_edit ? t("editor.readOnly") : d.needs_review ? t("editor.proposed") : undefined}
      actions={
        <>
          {d.can_edit && (
            <Explained info={tips("taskDuplicate")}>
              <ActionIcon
                variant="subtle"
                color="gray"
                aria-label={tr("duplicate")}
                loading={duplicating}
                onClick={() => duplicate(d, onOpen)}
              >
                <IconCopy size={16} />
              </ActionIcon>
            </Explained>
          )}
          {d.can_edit && (
            <Tooltip label={t("editor.delete")}>
              <ActionIcon
                variant="subtle"
                color="red"
                aria-label={t("editor.delete")}
                loading={deleting}
                onClick={() => void ask({ ...d, subtasks_total: d.subtasks.length }, onClose)}
              >
                <IconTrash size={16} />
              </ActionIcon>
            </Tooltip>
          )}
          <Tooltip label={tc("close")}>
            <ActionIcon variant="subtle" color="gray" aria-label={tc("close")} onClick={onClose}>
              <IconX size={16} />
            </ActionIcon>
          </Tooltip>
        </>
      }
    >
      {/* The fields start again from the saved task each time it changes; the sections below
          keep what is being typed in them (a subtask, a link) while the task is saved. */}
      <TaskWork detail={d} />
      <KeptForm value={d} version={d.updated_at}>
        {(detail) => <Fields detail={detail} onOpen={onOpen} />}
      </KeptForm>
      <div className="grid grid-cols-1 gap-4 border-t border-line pt-4 md:grid-cols-2">
        <Subtasks detail={d} onOpen={onOpen} />
        <Dependencies detail={d} onOpen={onOpen} />
        <Links detail={d} />
        <Reminders detail={d} />
      </div>
      <History id={d.id} />
    </Card>
  );
}

/** The task's own fields, saved together. */
function Fields({ detail: d, onOpen }: { detail: Detail; onOpen: (id: string) => void }) {
  const t = useTranslations("tasks");
  const tc = useTranslations("common");
  const update = useUpdateTask();
  const notify = useNotify();
  const errs = fieldErrors(update.error, useTranslations());
  const lists = useTaskLists();
  const labels = useTaskLabels();
  const people = useAssignables();
  const draftRequest = useUi((s) => s.draftRequest);
  const readOnly = !d.can_edit;
  const tz = useTimeZone();

  const due = d.due_at ? zonedParts(d.due_at, tz) : null;
  const initial = {
    title: d.title,
    notes: d.notes ?? "",
    status: d.status as (typeof STATUSES)[number],
    priority: d.priority,
    dueDate: due?.date ?? "",
    dueTime: d.due_has_time && due ? due.time : "",
    repeat: d.repeat ?? null,
    listId: d.list_id ?? "",
    assignee: d.assignee_user_id ?? null,
    agent: d.assignee_agent,
    start: d.alone?.start_on ?? (d.repeat ? "due" : "soon"),
    labelIds: d.label_ids,
    progress: d.progress,
  };
  const [v, setV] = useState(initial);
  const alone = useBegunAlone();
  /** Leaving it to Bragnan begins it, and when is still to be chosen. */
  const mayStart =
    alone &&
    v.agent &&
    (!d.assignee_agent || d.alone?.state === "waiting") &&
    ["todo", "in_progress"].includes(v.status);
  const start = v.dueDate ? v.start : "soon";
  const set = <K extends keyof typeof initial>(k: K, value: (typeof initial)[K]) =>
    setV((x) => ({ ...x, [k]: value }));
  /** What is being made from a list, with the name searched there. */
  const [making, setMaking] = useState<{ what: "list" | "label"; name: string } | null>(null);
  const changed = JSON.stringify(v) !== JSON.stringify(initial);
  useUnsaved(changed && !update.isPending && !update.isSuccess);

  const save = () => {
    const at = v.dueDate && v.dueTime ? zonedToIso(v.dueDate, v.dueTime, tz) : v.dueDate || null;
    /** Only what was changed here is said: the rest may have changed elsewhere since. */
    const told = <T,>(value: T, ...of: (keyof typeof initial)[]) =>
      of.some((k) => JSON.stringify(v[k]) !== JSON.stringify(initial[k])) ? value : undefined;
    const body: TaskInput & { id: string } = {
      id: d.id,
      title: told(v.title.trim(), "title"),
      notes: told(v.notes.trim() || null, "notes"),
      status: told(v.status, "status"),
      priority: told(v.priority, "priority"),
      due: told(at, "dueDate", "dueTime"),
      repeat: d.parent_id ? undefined : told(v.repeat, "repeat"),
      list_id: d.parent_id ? undefined : told(v.listId || null, "listId"),
      assignee_user_id: told(v.assignee, "assignee"),
      assignee_agent: told(v.agent, "agent"),
      // Said again only when it changes something: it would begin a finished task again.
      start: mayStart && (!d.assignee_agent || v.start !== initial.start) ? start : undefined,
      label_ids: told(v.labelIds, "labelIds"),
      progress: told(v.progress, "progress"),
    };
    update.mutate(body, { onError: notify.error, onSuccess: () => notify.saved() });
  };

  const here = (x: { workspace_id: string }) => x.workspace_id === d.workspace_id;
  const swatch = (color: string) => (
    <ColorSwatch
      color={`var(--mantine-color-${mantineColor(color)}-6)`}
      size={12}
      withShadow={false}
      aria-hidden="true"
    />
  );
  const make = (what: "list" | "label") => ({
    label: what === "list" ? t("editor.newList") : t("editor.newLabel"),
    icon: <IconPlus size={14} aria-hidden="true" />,
    run: (name: string) => setMaking({ what, name }),
  });
  const missing = !v.title.trim();

  return (
    <>
      {d.parent && (
        <p className="m-0 text-xs text-muted">
          {t("editor.subtaskOf")}{" "}
          <Anchor component="button" type="button" size="xs" onClick={() => onOpen(d.parent!.id)}>
            {d.parent.title}
          </Anchor>
        </p>
      )}
      <form
        className="flex flex-col gap-4"
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <TextInput
          size="xs"
          label={t("editor.title")}
          value={v.title}
          maxLength={300}
          disabled={readOnly}
          data-reason-shown
          error={errs.title}
          onChange={(e) => set("title", e.currentTarget.value)}
        />
        <Textarea
          size="xs"
          autosize
          minRows={2}
          maxRows={10}
          label={t("editor.notes")}
          value={v.notes}
          disabled={readOnly}
          data-reason-shown
          error={errs.notes}
          onChange={(e) => set("notes", e.currentTarget.value)}
        />
        <div className="grid grid-cols-2 items-start gap-3">
          <Select
            size="xs"
            label={t("editor.status")}
            data={STATUSES.map((s) => ({
              value: s,
              label: t(`statuses.${s}`),
              icon: <StatusIcon status={s} />,
            }))}
            value={v.status}
            allowDeselect={false}
            disabled={readOnly}
            data-reason-shown
            onChange={(s) => set("status", (s ?? "todo") as (typeof STATUSES)[number])}
          />
          <Select
            size="xs"
            label={t("editor.priority")}
            data={([0, 1, 2, 3, 4] as const).map((p) => ({
              value: String(p),
              label: t(`priorities.${p}`),
              icon: <PriorityIcon priority={p} />,
            }))}
            value={String(v.priority)}
            allowDeselect={false}
            disabled={readOnly}
            data-reason-shown
            onChange={(p) => set("priority", Number(p ?? 0))}
          />
          <DateTimeField
            className="col-span-2 sm:col-span-1"
            size="xs"
            label={t("editor.due")}
            date={v.dueDate}
            time={v.dueTime}
            timeOptional
            clearable
            near
            disabled={readOnly}
            data-reason-shown
            error={errs.due}
            onChange={(dueDate, dueTime) =>
              setV((x) => ({ ...x, dueDate, dueTime, repeat: dueDate ? x.repeat : null }))
            }
          />
          {!d.parent_id && (
            <DisabledReason
              className="col-span-2 block sm:col-span-1"
              reason={!readOnly && !v.dueDate ? t("editor.needsDate") : null}
            >
              <Select
                size="xs"
                label={t("editor.repeat")}
                description={v.repeat ? t("editor.repeatHelp") : undefined}
                inputWrapperOrder={["label", "input", "description", "error"]}
                data={(["never", ...REPEATS] as const).map((r) => ({ value: r, label: t(`repeats.${r}`) }))}
                value={v.repeat ?? "never"}
                allowDeselect={false}
                leftSection={<IconRepeat size={14} aria-hidden="true" />}
                disabled={readOnly || !v.dueDate}
                error={errs.repeat}
                onChange={(r) => set("repeat", !r || r === "never" ? null : (r as Repeat))}
              />
            </DisabledReason>
          )}
          {!d.parent_id && (
            <Select
              size="xs"
              label={t("editor.list")}
              data={[
                {
                  value: "",
                  label: t("places.inbox"),
                  icon: <IconInbox size={14} className="text-muted" aria-hidden="true" />,
                },
                ...(lists.data ?? [])
                  .filter(here)
                  .map((l) => ({ value: l.id, label: l.name, icon: swatch(l.color) })),
              ]}
              value={v.listId}
              allowDeselect={false}
              disabled={readOnly}
              data-reason-shown
              error={errs.list_id}
              actions={[make("list")]}
              onChange={(id) => set("listId", id ?? "")}
            />
          )}
          <Select
            size="xs"
            label={t("editor.assignee")}
            data={(people.data ?? []).filter(here).map((p) => ({ value: p.user_id, label: p.display_name }))}
            value={v.assignee}
            clearable
            placeholder={t("editor.nobody")}
            disabled={readOnly}
            data-reason-shown
            error={errs.assignee_user_id}
            onChange={(id) => set("assignee", id)}
          />
          <MultiSelect
            className="col-span-2 sm:col-span-1"
            size="xs"
            label={t("editor.labels")}
            placeholder={t("editor.noLabels")}
            data={(labels.data ?? [])
              .filter(here)
              .map((l) => ({ value: l.id, label: l.name, icon: swatch(l.color) }))}
            value={v.labelIds}
            disabled={readOnly}
            data-reason-shown
            error={errs.label_ids}
            actions={[make("label")]}
            onChange={(ids) => set("labelIds", ids)}
          />
          <Input.Wrapper
            className="col-span-2 sm:col-span-1"
            size="xs"
            label={t("editor.progress")}
            labelElement="div"
          >
            <div className="flex items-center gap-3">
              <Slider
                className="min-w-0 flex-1"
                size="sm"
                color="accent"
                value={v.progress}
                step={5}
                disabled={readOnly}
                data-reason-shown
                label={null}
                onChange={(p) => set("progress", p)}
                thumbLabel={t("editor.progress")}
              />
              <NumberInput
                size="xs"
                w={76}
                aria-label={t("editor.percent")}
                min={0}
                max={100}
                clampBehavior="strict"
                allowDecimal={false}
                suffix="%"
                value={v.progress}
                disabled={readOnly}
                data-reason-shown
                error={errs.progress}
                onChange={(p) => set("progress", Number(p) || 0)}
              />
            </div>
          </Input.Wrapper>
        </div>
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-surface px-3 py-2">
          <Switch
            className="min-w-0 sm:flex-[1_1_320px]"
            size="xs"
            color="accent"
            label={t("editor.agent")}
            description={alone ? t("editor.agentAloneHelp") : t("editor.agentHelp")}
            checked={v.agent}
            disabled={readOnly}
            data-reason-shown
            onChange={(e) => set("agent", e.currentTarget.checked)}
          />
          <Tooltip label={t("editor.agentAskHelp")} multiline maw={280}>
            <Button
              size="xs"
              variant="default"
              leftSection={<IconRobot size={14} aria-hidden="true" />}
              onClick={() => draftRequest(t("editor.agentRequest", { title: d.title }))}
            >
              {t("editor.agentAsk")}
            </Button>
          </Tooltip>
          {mayStart && (
            <Select
              className="basis-full"
              size="xs"
              label={t("editor.agentStart")}
              description={v.dueDate ? t("editor.agentStartInfo") : t("editor.agentNeedsDate")}
              data={(["soon", "due"] as const).map((s) => ({
                value: s,
                label: t(`editor.agentStarts.${s}.name`),
                hint: t(`editor.agentStarts.${s}.about`),
                disabled: s === "due" && !v.dueDate,
              }))}
              value={start}
              allowDeselect={false}
              disabled={readOnly}
              data-reason-shown
              onChange={(s) => set("start", s === "due" ? "due" : "soon")}
            />
          )}
        </div>
        {!readOnly && (
          <div className="flex flex-wrap justify-end gap-2">
            {d.needs_review && (
              <Button
                size="xs"
                variant="default"
                onClick={() => update.mutate({ id: d.id, needs_review: false }, { onError: notify.error })}
              >
                {t("proposals.accept")}
              </Button>
            )}
            <SubmitButton
              size="xs"
              loading={update.isPending}
              disabled={missing || !changed}
              reason={missing ? t("needsTitle") : tc("nothingChanged")}
            >
              {tc("save")}
            </SubmitButton>
          </div>
        )}
      </form>
      <FormModal
        opened={making !== null}
        onClose={() => setMaking(null)}
        title={making?.what === "label" ? t("labels.new") : t("lists.new")}
        size="md"
      >
        {making?.what === "list" && (
          <NewList
            name={making.name}
            workspace={d.workspace_id}
            onDone={(id) => {
              if (id) set("listId", id);
              setMaking(null);
            }}
          />
        )}
        {making?.what === "label" && (
          <NewLabel
            name={making.name}
            workspace={d.workspace_id}
            onDone={(id) => {
              if (id) setV((x) => ({ ...x, labelIds: [...x.labelIds, id] }));
              setMaking(null);
            }}
          />
        )}
      </FormModal>
    </>
  );
}

function Section({
  title,
  action,
  children,
}: {
  title: string;
  action?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <div className="flex flex-col gap-2">
      <div className="flex min-h-[26px] items-center justify-between gap-2">
        <h4 className="m-0 text-[13px] font-semibold">{title}</h4>
        {action}
      </div>
      {children}
    </div>
  );
}

function Subtasks({ detail: d, onOpen }: { detail: Detail; onOpen: (id: string) => void }) {
  const t = useTranslations("tasks");
  const create = useCreateTask();
  const notify = useNotify();
  const [title, setTitle] = useState("");
  return (
    <Section title={t("editor.subtasks")}>
      {d.subtasks.length === 0 ? (
        <Empty>{t("editor.noSubtasks")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {d.subtasks.map((s) => (
            <TaskRow key={s.id} task={s} onOpen={onOpen} />
          ))}
        </ul>
      )}
      {d.can_edit && (
        <form
          className="flex items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            create.mutate(
              { title: title.trim(), parent_id: d.id },
              { onError: notify.error, onSuccess: () => setTitle("") },
            );
          }}
        >
          <TextInput
            className="min-w-0 flex-1"
            size="xs"
            aria-label={t("editor.addSubtask")}
            placeholder={t("editor.addSubtask")}
            value={title}
            maxLength={300}
            onChange={(e) => setTitle(e.currentTarget.value)}
          />
          <SubmitButton
            size="xs"
            disabled={!title.trim()}
            reason={t("needsTitle")}
            loading={create.isPending}
          >
            {t("add")}
          </SubmitButton>
        </form>
      )}
    </Section>
  );
}

function Dependencies({ detail: d, onOpen }: { detail: Detail; onOpen: (id: string) => void }) {
  const t = useTranslations("tasks");
  const add = useAddDependency();
  const sure = useSure();
  const removeDep = useRemoveDependency();
  const notify = useNotify();
  const candidates = useTasks({ place: "all", status: "todo,in_progress", sort: "updated" });
  const taken = new Set([d.id, ...d.depends_on.map((x) => x.id)]);
  const options = (candidates.data ?? [])
    .filter((c) => !taken.has(c.id) && c.workspace_id === d.workspace_id)
    .map((c) => ({ value: c.id, label: c.title }));
  return (
    <Section title={t("editor.waitsFor")}>
      {d.depends_on.length === 0 ? (
        <Empty>{t("editor.noDependencies")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {d.depends_on.map((x) => (
            <li key={x.id} className="flex items-center gap-2 text-sm">
              {x.status === "todo" || x.status === "in_progress" ? (
                <IconLock
                  size={14}
                  className="text-[var(--mantine-color-yellow-6)]"
                  aria-label={t("blocked")}
                />
              ) : (
                <InfoBadge info={t(`statusesInfo.${x.status}`)} size="xs" variant="light" color="gray">
                  {t(`statuses.${x.status}`)}
                </InfoBadge>
              )}
              <Anchor
                component="button"
                type="button"
                size="sm"
                className="min-w-0 flex-1 truncate text-start"
                onClick={() => onOpen(x.id)}
              >
                {x.title}
              </Anchor>
              {d.can_edit && (
                <Tooltip label={t("editor.removeDependency", { title: x.title })}>
                  <ActionIcon
                    variant="subtle"
                    color="gray"
                    aria-label={t("editor.removeDependency", { title: x.title })}
                    onClick={() =>
                      void sure("taskDependency", { title: x.title }, () =>
                        removeDep.mutate({ id: d.id, depends_on: x.id }, { onError: notify.error }),
                      )
                    }
                  >
                    <IconX size={14} />
                  </ActionIcon>
                </Tooltip>
              )}
            </li>
          ))}
        </ul>
      )}
      {d.blocking.length > 0 && (
        <p className="m-0 text-xs text-muted">
          {t("editor.blocking", { titles: d.blocking.map((b) => b.title).join(", ") })}
        </p>
      )}
      {d.can_edit && (
        <Select
          size="xs"
          aria-label={t("editor.addDependency")}
          placeholder={t("editor.addDependency")}
          data={options}
          value={null}
          nothingFoundMessage={t("editor.noCandidates")}
          onChange={(v) => v && add.mutate({ id: d.id, depends_on: v }, { onError: notify.error })}
        />
      )}
    </Section>
  );
}

function Links({ detail: d }: { detail: Detail }) {
  const t = useTranslations("tasks");
  const sure = useSure();
  const removeLink = useRemoveTaskLink();
  const notify = useNotify();
  const [adding, setAdding] = useState(false);
  return (
    <Section
      title={t("editor.links")}
      action={
        d.can_edit && (
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            onClick={() => setAdding(true)}
          >
            {t("editor.addLink")}
          </Button>
        )
      }
    >
      {d.link_list.length === 0 ? (
        <Empty>{t("editor.noLinks")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {d.link_list.map((l) => (
            <li key={l.id} className="flex items-center gap-2 text-sm">
              <IconLink size={14} className="text-muted" aria-hidden="true" />
              {l.url ? (
                <Anchor
                  href={l.url}
                  target="_blank"
                  rel="noopener noreferrer nofollow"
                  size="sm"
                  className="min-w-0 flex-1 truncate"
                >
                  {l.title} <IconExternalLink size={12} aria-hidden="true" />
                </Anchor>
              ) : (
                <span className="min-w-0 flex-1 truncate">
                  {l.title} <span className="text-xs text-muted">· {t(`linkKinds.${l.kind}`)}</span>
                </span>
              )}
              {d.can_edit && (
                <Tooltip label={t("editor.removeLink", { title: l.title })}>
                  <ActionIcon
                    variant="subtle"
                    color="gray"
                    aria-label={t("editor.removeLink", { title: l.title })}
                    onClick={() =>
                      void sure("taskLink", { title: l.title }, () =>
                        removeLink.mutate({ id: d.id, link_id: l.id }, { onError: notify.error }),
                      )
                    }
                  >
                    <IconX size={14} />
                  </ActionIcon>
                </Tooltip>
              )}
            </li>
          ))}
        </ul>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("editor.addLink")} size="md">
        <AddLink task={d.id} onDone={() => setAdding(false)} />
      </FormModal>
    </Section>
  );
}

function AddLink({ task, onDone }: { task: string; onDone: () => void }) {
  const t = useTranslations("tasks");
  const add = useAddTaskLink();
  const notify = useNotify();
  const errs = fieldErrors(add.error, useTranslations());
  const [url, setUrl] = useState("");
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("editor.addLink")}
      onSubmit={(e) => {
        e.preventDefault();
        add.mutate(
          { id: task, url: url.trim() },
          {
            onError: notify.error,
            onSuccess: () => {
              notify.saved();
              onDone();
            },
          },
        );
      }}
    >
      <TextInput
        data-autofocus
        type="url"
        label={t("editor.addLink")}
        placeholder="https://"
        value={url}
        error={errs.url}
        onChange={(e) => setUrl(e.currentTarget.value)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!url.trim()} loading={add.isPending}>
          {t("add")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function Reminders({ detail: d }: { detail: Detail }) {
  const t = useTranslations("tasks");
  const format = useFormatter();
  const sure = useSure();
  const removeReminder = useRemoveReminder();
  const notify = useNotify();
  const tz = useTimeZone();
  const [adding, setAdding] = useState(false);
  const pending = d.reminders.filter((r) => !r.sent_at);
  return (
    <Section
      title={t("editor.reminders")}
      action={
        <Button
          size="compact-sm"
          variant="default"
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          onClick={() => setAdding(true)}
        >
          {t("editor.newReminder")}
        </Button>
      }
    >
      {pending.length === 0 ? (
        <Empty>{t("editor.noReminders")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {pending.map((r) => (
            <li key={r.id} className="flex items-center gap-2 text-sm">
              <IconBell size={14} className="text-accent" aria-hidden="true" />
              <span className="min-w-0 flex-1">
                {format.dateTime(new Date(r.remind_at), {
                  dateStyle: "medium",
                  timeStyle: "short",
                  timeZone: tz,
                })}
              </span>
              <Tooltip label={t("editor.removeReminder")}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  aria-label={t("editor.removeReminder")}
                  onClick={() =>
                    void sure("taskReminder", {}, () =>
                      removeReminder.mutate({ id: d.id, reminder_id: r.id }, { onError: notify.error }),
                    )
                  }
                >
                  <IconX size={14} />
                </ActionIcon>
              </Tooltip>
            </li>
          ))}
        </ul>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("editor.newReminder")} size="md">
        <AddReminder task={d.id} onDone={() => setAdding(false)} />
      </FormModal>
    </Section>
  );
}

function AddReminder({ task, onDone }: { task: string; onDone: () => void }) {
  const t = useTranslations("tasks");
  const add = useAddReminder();
  const notify = useNotify();
  const errs = fieldErrors(add.error, useTranslations());
  const tz = useTimeZone();
  const [at, setAt] = useState({ date: "", time: "" });
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("editor.newReminder")}
      onSubmit={(e) => {
        e.preventDefault();
        add.mutate(
          { id: task, remind_at: zonedToIso(at.date, at.time, tz) },
          {
            onError: notify.error,
            onSuccess: () => {
              notify.saved();
              onDone();
            },
          },
        );
      }}
    >
      <DateTimeField
        data-autofocus
        label={t("editor.addReminder")}
        date={at.date}
        time={at.time}
        near
        error={errs.remind_at}
        onChange={(date, time) => setAt({ date, time })}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!at.date} loading={add.isPending}>
          {t("add")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function History({ id }: { id: string }) {
  const t = useTranslations("tasks");
  const format = useFormatter();
  const me = useMe();
  const tz = useTimeZone();
  const events = useTaskEvents(id);
  const [open, setOpen] = useState(false);
  return (
    <Section title={t("history.title")}>
      {!open ? (
        <div>
          <Button size="compact-xs" variant="default" onClick={() => setOpen(true)}>
            {t("history.show")}
          </Button>
        </div>
      ) : !events.data ? (
        <Loader color="accent" size="xs" />
      ) : (
        <ol className="m-0 flex list-none flex-col gap-2 p-0">
          {events.data.map((e) => {
            const who = e.by_agent
              ? t("history.agentOf", { name: e.actor_name ?? "?" })
              : e.actor_user_id === me.data?.user.id
                ? t("history.you")
                : (e.actor_name ?? t("history.someone"));
            const known = [
              "created",
              "status",
              "updated",
              "dependency_added",
              "dependency_removed",
              "link_added",
              "link_removed",
              "reminder_added",
              "repeated",
              "left",
              "stopped",
            ];
            const what = known.includes(e.kind) ? t(`history.kinds.${e.kind}`) : e.kind;
            const changes = e.kind === "updated" || e.kind === "status" ? Object.keys(e.data as object) : [];
            return (
              <li key={e.id} className="flex flex-wrap items-baseline gap-2 text-xs">
                <span className="text-muted">
                  {format.dateTime(new Date(e.created_at), {
                    dateStyle: "short",
                    timeStyle: "short",
                    timeZone: tz,
                  })}
                </span>
                <span>
                  {who} · {what}
                  {changes.length > 0 &&
                    ` (${changes.map((c) => (t.has(`history.fields.${c}`) ? t(`history.fields.${c}`) : c)).join(", ")})`}
                </span>
              </li>
            );
          })}
        </ol>
      )}
    </Section>
  );
}
