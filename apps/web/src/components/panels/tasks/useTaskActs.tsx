"use client";

import { IconCircleHalf2, IconCopy, IconFlag, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCreateTask, useDeleteTask, useUpdateTask } from "@/lib/api";
import type { Act } from "@/lib/rightClick";
import { useTimeZone, zonedParts } from "@/lib/zoned";
import { confirmAction } from "../../Confirm";
import { useNotify } from "../ui";
import { PriorityIcon, StatusIcon, STATUSES, type Task } from "./meta";

/** Deletes a task once the person said yes: its subtasks go with it. */
export function useAskDeleteTask() {
  const t = useTranslations("tasks.editor");
  const notify = useNotify();
  const remove = useDeleteTask();
  const ask = async (task: Pick<Task, "id" | "title" | "subtasks_total">, onDeleted?: () => void) => {
    const { title, subtasks_total: count } = task;
    const ok = await confirmAction({
      message: count ? t("deleteWithSubtasks", { title, count }) : t("deleteAsk", { title }),
      confirmLabel: t("delete"),
    });
    if (ok) remove.mutate(task.id, { onError: notify.error, onSuccess: onDeleted });
  };
  return { ask, deleting: remove.isPending };
}

/** A new task with what this one says, to do from the start. */
export function useDuplicateTask() {
  const t = useTranslations("rightClick");
  const notify = useNotify();
  const create = useCreateTask();
  const tz = useTimeZone();
  const duplicate = (task: Task, onMade?: (id: string) => void) =>
    create.mutate(
      {
        title: t("copyName", { name: task.title }).slice(0, 300),
        workspace_id: task.workspace_id,
        notes: task.notes,
        priority: task.priority,
        due: task.due_at && !task.due_has_time ? zonedParts(task.due_at, tz).date : task.due_at,
        repeat: task.parent_id ? undefined : task.repeat,
        list_id: task.parent_id ? undefined : task.list_id,
        parent_id: task.parent_id,
        assignee_user_id: task.assignee_user_id,
        // Left to Bragnan, it would begin at once: the person leaves the copy to it when it is ready.
        label_ids: task.label_ids,
      },
      {
        onError: notify.error,
        onSuccess: (made) => {
          notify.saved(t("duplicated"));
          onMade?.(made.id);
        },
      },
    );
  return { duplicate, duplicating: create.isPending };
}

/** What a right-click offers on a task, wherever it is shown. */
export function useTaskActs(task: Task, onOpen: (id: string) => void): () => Act[] {
  const t = useTranslations("tasks");
  const tr = useTranslations("rightClick");
  const tips = useTranslations("tips");
  const notify = useNotify();
  const update = useUpdateTask();
  const { duplicate } = useDuplicateTask();
  const { ask } = useAskDeleteTask();
  return () => {
    const off = task.can_edit ? undefined : t("editor.readOnly");
    const waits = task.blocked ? t("blockedInfo") : undefined;
    return [
      {
        id: "status",
        label: t("editor.status"),
        sign: <IconCircleHalf2 size={16} stroke={1.7} />,
        off,
        acts: STATUSES.map((status) => ({
          id: status,
          label: t(`statuses.${status}`),
          sign: <StatusIcon status={status} />,
          off: status === "done" && task.status !== "done" ? waits : undefined,
          on: task.status === status,
          run: () => update.mutate({ id: task.id, status }, { onError: notify.error }),
        })),
      },
      {
        id: "priority",
        label: t("editor.priority"),
        sign: <IconFlag size={16} stroke={1.7} />,
        off,
        acts: ([0, 1, 2, 3, 4] as const).map((priority) => ({
          id: String(priority),
          label: t(`priorities.${priority}`),
          sign: <PriorityIcon priority={priority} />,
          on: task.priority === priority,
          run: () => update.mutate({ id: task.id, priority }, { onError: notify.error }),
        })),
      },
      {
        id: "duplicate",
        label: tr("duplicate"),
        hint: tips("taskDuplicate"),
        sign: <IconCopy size={16} stroke={1.7} />,
        off,
        run: () => duplicate(task, onOpen),
      },
      {
        id: "delete",
        label: t("editor.delete"),
        sign: <IconTrash size={16} stroke={1.7} />,
        danger: true,
        off,
        run: () => void ask(task),
      },
    ];
  };
}
