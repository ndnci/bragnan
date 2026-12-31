"use client";

import { Checkbox } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useUpdateTask } from "@/lib/api";
import { useThing } from "@/lib/thing";
import { DisabledReason } from "../../Explain";
import { Empty, useNotify } from "../ui";
import { TaskMeta, type Task } from "./meta";
import { useTaskActs } from "./useTaskActs";

/** Tasks as a list: tick to finish, select to open. */
export function TaskRows({
  tasks,
  onOpen,
  empty,
}: {
  tasks: Task[];
  onOpen: (id: string) => void;
  empty: string;
}) {
  const t = useTranslations("tasks");
  if (tasks.length === 0) return <Empty>{empty}</Empty>;
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("listLabel")}>
      {tasks.map((task) => (
        <TaskRow key={task.id} task={task} onOpen={onOpen} />
      ))}
    </ul>
  );
}

export function TaskRow({ task, onOpen }: { task: Task; onOpen: (id: string) => void }) {
  const t = useTranslations("tasks");
  const update = useUpdateTask();
  const notify = useNotify();
  const done = task.status === "done";
  const thing = useThing(useTaskActs(task, onOpen));
  return (
    <li
      ref={thing}
      data-thing={task.title}
      className="flex items-start gap-3 rounded-xl border border-line bg-surface px-3 py-2"
    >
      <DisabledReason
        reason={!task.can_edit ? t("editor.readOnly") : task.blocked && !done ? t("blockedInfo") : null}
      >
        <Checkbox
          mt={2}
          size="sm"
          color="accent"
          checked={done}
          disabled={!task.can_edit || (task.blocked && !done) || update.isPending}
          aria-label={done ? t("reopen", { title: task.title }) : t("complete", { title: task.title })}
          data-does={done ? undefined : t("alone.done")}
          onChange={() =>
            update.mutate({ id: task.id, status: done ? "todo" : "done" }, { onError: notify.error })
          }
        />
      </DisabledReason>
      <button
        type="button"
        className="min-w-0 flex-1 cursor-pointer text-start"
        onClick={() => onOpen(task.id)}
      >
        <span
          className={`block text-sm ${done || task.status === "cancelled" ? "text-muted line-through" : ""}`}
        >
          {task.title}
        </span>
        <TaskMeta task={task} />
      </button>
    </li>
  );
}
