"use client";

import type { Schemas } from "@bragnan/sdk";
import {
  ActionIcon,
  Anchor,
  Button,
  Loader,
  MultiSelect,
  Select,
  Slider,
  Switch,
  Textarea,
  TextInput,
  Tooltip,
} from "@mantine/core";
import {
  IconBell,
  IconExternalLink,
  IconLink,
  IconLock,
  IconPlus,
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
  useDeleteTask,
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
import { DisabledReason, InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, Empty, PanelSkeleton, useNotify } from "../ui";
import { STATUSES } from "./meta";
import { TaskRow } from "./TaskRows";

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
  return (
    <Card
      id="task-editor-title"
      title={d.title}
      intro={!d.can_edit ? t("editor.readOnly") : d.needs_review ? t("editor.proposed") : undefined}
      actions={
        <Tooltip label={tc("close")}>
          <ActionIcon variant="subtle" color="gray" aria-label={tc("close")} onClick={onClose}>
            <IconX size={16} />
          </ActionIcon>
        </Tooltip>
      }
    >
      {/* The fields start again from the saved task each time it changes; the sections below
          keep what is being typed in them (a subtask, a link) while the task is saved. */}
      <Fields key={d.updated_at} detail={d} onClose={onClose} onOpen={onOpen} />
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        <Subtasks detail={d} onOpen={onOpen} />
        <Dependencies detail={d} onOpen={onOpen} />
        <Links detail={d} />
        <Reminders detail={d} />
      </div>
      <History id={d.id} />
    </Card>
  );
}

/** The task's own fields, with Save and Delete. */
function Fields({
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
  const update = useUpdateTask();
  const remove = useDeleteTask();
  const notify = useNotify();
  const errs = fieldErrors(update.error, useTranslations());
  const lists = useTaskLists();
  const labels = useTaskLabels();
  const people = useAssignables();
  const readOnly = !d.can_edit;
  const tz = useTimeZone();

  const due = d.due_at ? zonedParts(d.due_at, tz) : null;
  const [title, setTitle] = useState(d.title);
  const [notes, setNotes] = useState(d.notes ?? "");
  const [status, setStatus] = useState<string>(d.status);
  const [priority, setPriority] = useState(String(d.priority));
  const [dueDate, setDueDate] = useState(due?.date ?? "");
  const [dueTime, setDueTime] = useState(d.due_has_time && due ? due.time : "");
  const [listId, setListId] = useState<string | null>(d.list_id ?? null);
  const [assignee, setAssignee] = useState<string | null>(d.assignee_user_id ?? null);
  const [agent, setAgent] = useState(d.assignee_agent);
  const [labelIds, setLabelIds] = useState<string[]>(d.label_ids);
  const [progress, setProgress] = useState(d.progress);
  const [confirmDelete, setConfirmDelete] = useState(false);

  const save = () => {
    let dueValue: string | null = null;
    if (dueDate) dueValue = dueTime ? zonedToIso(dueDate, dueTime, tz) : dueDate;
    const body: TaskInput & { id: string } = {
      id: d.id,
      title: title.trim(),
      notes: notes.trim() || null,
      status: status as TaskInput["status"],
      priority: Number(priority),
      due: dueValue,
      list_id: d.parent_id ? undefined : listId,
      assignee_user_id: assignee,
      assignee_agent: agent,
      label_ids: labelIds,
      progress,
    };
    update.mutate(body, { onError: notify.error, onSuccess: () => notify.saved() });
  };

  const sameWorkspace = (ws: string) => ws === d.workspace_id;
  const listOptions = [
    { value: "", label: t("places.inbox") },
    ...(lists.data ?? [])
      .filter((l) => sameWorkspace(l.workspace_id))
      .map((l) => ({ value: l.id, label: l.name })),
  ];
  const peopleOptions = (people.data ?? [])
    .filter((p) => sameWorkspace(p.workspace_id))
    .map((p) => ({ value: p.user_id, label: p.display_name }));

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
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <TextInput
          size="xs"
          label={t("editor.title")}
          value={title}
          maxLength={300}
          disabled={readOnly}
          data-reason-shown
          error={errs.title}
          onChange={(e) => setTitle(e.currentTarget.value)}
        />
        <Textarea
          size="xs"
          autosize
          minRows={2}
          maxRows={10}
          label={t("editor.notes")}
          value={notes}
          disabled={readOnly}
          data-reason-shown
          error={errs.notes}
          onChange={(e) => setNotes(e.currentTarget.value)}
        />
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
          <Select
            searchable={false}
            size="xs"
            label={t("editor.status")}
            data={STATUSES.map((s) => ({ value: s, label: t(`statuses.${s}`) }))}
            value={status}
            allowDeselect={false}
            disabled={readOnly}
            data-reason-shown
            onChange={(v) => setStatus(v ?? "todo")}
          />
          <Select
            searchable={false}
            size="xs"
            label={t("editor.priority")}
            data={[0, 1, 2, 3, 4].map((p) => ({ value: String(p), label: t(`priorities.${p}`) }))}
            value={priority}
            allowDeselect={false}
            disabled={readOnly}
            data-reason-shown
            onChange={(v) => setPriority(v ?? "0")}
          />
          <TextInput
            size="xs"
            type="date"
            label={t("editor.dueDate")}
            value={dueDate}
            disabled={readOnly}
            data-reason-shown
            error={errs.due}
            onChange={(e) => setDueDate(e.currentTarget.value)}
          />
          <DisabledReason className="block" reason={!readOnly && !dueDate ? t("editor.needsDate") : null}>
            <TextInput
              size="xs"
              type="time"
              label={t("editor.dueTime")}
              value={dueTime}
              disabled={readOnly || !dueDate}
              onChange={(e) => setDueTime(e.currentTarget.value)}
            />
          </DisabledReason>
          {!d.parent_id && (
            <Select
              size="xs"
              label={t("editor.list")}
              data={listOptions}
              value={listId ?? ""}
              allowDeselect={false}
              disabled={readOnly}
              data-reason-shown
              onChange={(v) => setListId(v || null)}
            />
          )}
          <Select
            size="xs"
            label={t("editor.assignee")}
            data={peopleOptions}
            value={assignee}
            clearable
            placeholder={t("editor.nobody")}
            disabled={readOnly}
            data-reason-shown
            error={errs.assignee_user_id}
            onChange={setAssignee}
          />
          <MultiSelect
            className="col-span-2"
            size="xs"
            label={t("editor.labels")}
            data={(labels.data ?? [])
              .filter((l) => sameWorkspace(l.workspace_id))
              .map((l) => ({ value: l.id, label: l.name }))}
            value={labelIds}
            disabled={readOnly}
            data-reason-shown
            error={errs.label_ids}
            onChange={setLabelIds}
          />
        </div>
        <div className="grid grid-cols-1 items-center gap-3 sm:grid-cols-2">
          <div className="flex flex-col gap-1">
            <span className="text-xs font-medium">
              {t("editor.progress")} · {progress}%
            </span>
            <Slider
              size="sm"
              color="accent"
              value={progress}
              step={5}
              disabled={readOnly}
              data-reason-shown
              label={(v) => `${v}%`}
              onChange={setProgress}
              thumbLabel={t("editor.progress")}
            />
          </div>
          <Switch
            size="xs"
            color="accent"
            label={t("editor.agent")}
            checked={agent}
            disabled={readOnly}
            data-reason-shown
            onChange={(e) => setAgent(e.currentTarget.checked)}
          />
        </div>
        {!readOnly && (
          <div className="flex flex-wrap items-center gap-2">
            <SubmitButton
              size="compact-sm"
              loading={update.isPending}
              disabled={!title.trim()}
              reason={t("needsTitle")}
            >
              {tc("save")}
            </SubmitButton>
            {d.needs_review && (
              <Button
                size="compact-sm"
                variant="default"
                onClick={() => update.mutate({ id: d.id, needs_review: false }, { onError: notify.error })}
              >
                {t("proposals.accept")}
              </Button>
            )}
            <span className="flex-1" />
            {confirmDelete ? (
              <Button
                size="compact-sm"
                color="red"
                loading={remove.isPending}
                onClick={() => remove.mutate(d.id, { onError: notify.error, onSuccess: onClose })}
              >
                {d.subtasks.length > 0
                  ? t("editor.confirmDeleteWithSubtasks", { count: d.subtasks.length })
                  : t("editor.confirmDelete")}
              </Button>
            ) : (
              <Button
                size="compact-sm"
                variant="subtle"
                color="red"
                leftSection={<IconTrash size={14} />}
                onClick={() => setConfirmDelete(true)}
              >
                {t("editor.delete")}
              </Button>
            )}
          </div>
        )}
      </form>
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
                className="min-w-0 flex-1 truncate text-left"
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
                      removeDep.mutate({ id: d.id, depends_on: x.id }, { onError: notify.error })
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
          searchable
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
                    onClick={() => removeLink.mutate({ id: d.id, link_id: l.id }, { onError: notify.error })}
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
                    removeReminder.mutate({ id: d.id, reminder_id: r.id }, { onError: notify.error })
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
  const [at, setAt] = useState("");
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("editor.newReminder")}
      onSubmit={(e) => {
        e.preventDefault();
        add.mutate(
          { id: task, remind_at: zonedToIso(at.slice(0, 10), at.slice(11, 16), tz) },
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
        type="datetime-local"
        label={t("editor.addReminder")}
        value={at}
        error={errs.remind_at}
        onChange={(e) => setAt(e.currentTarget.value)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!at} loading={add.isPending}>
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
