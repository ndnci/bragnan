"use client";

import { Button } from "@mantine/core";
import { IconArrowLeft, IconArrowRight } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useUpdateTask } from "@/lib/api";
import { useThing } from "@/lib/thing";
import { DisabledReason } from "../../Explain";
import { Lanes } from "../../Lanes";
import { Empty, useNotify } from "../ui";
import { TaskMeta, type Task } from "./meta";
import { useTaskActs } from "./useTaskActs";

const COLUMNS = ["todo", "in_progress", "done"] as const;
type Column = (typeof COLUMNS)[number];

/** The tasks in three columns: a card is dragged to another, or moved one column at a time with labelled buttons. */
export function Board({ tasks, onOpen }: { tasks: Task[]; onOpen: (id: string) => void }) {
  const t = useTranslations("tasks");
  const update = useUpdateTask();
  const notify = useNotify();
  const move = (task: Task, status: string) =>
    update.mutate({ id: task.id, status: status as Column }, { onError: notify.error });
  return (
    <Lanes
      lanes={COLUMNS.map((col) => ({
        id: col,
        name: t(`statuses.${col}`),
        items: tasks.filter((x) => x.status === col),
      }))}
      nameOf={(task) => task.title}
      canMove={(task) => task.can_edit}
      refuses={(task, to) => (to === "done" && task.blocked ? t("blockedInfo") : null)}
      onMove={move}
      empty={<Empty>{t("columnEmpty")}</Empty>}
      menu={false}
      card={(task, column) => (
        <Card
          task={task}
          column={column as Column}
          busy={update.isPending}
          onMove={(to) => move(task, to)}
          onOpen={onOpen}
        />
      )}
    />
  );
}

function Card({
  task,
  column,
  busy,
  onMove,
  onOpen,
}: {
  task: Task;
  column: Column;
  busy: boolean;
  onMove: (to: Column) => void;
  onOpen: (id: string) => void;
}) {
  const t = useTranslations("tasks");
  const i = COLUMNS.indexOf(column);
  const before = i > 0 ? COLUMNS[i - 1] : null;
  const after = i < COLUMNS.length - 1 ? COLUMNS[i + 1] : null;
  const thing = useThing(useTaskActs(task, onOpen));
  return (
    <div ref={thing} data-thing={task.title} className="flex flex-col gap-2 px-3 py-2">
      <button type="button" className="cursor-pointer text-start" onClick={() => onOpen(task.id)}>
        <span className="block text-sm">{task.title}</span>
        <TaskMeta task={task} />
      </button>
      {task.can_edit && (
        <div className="flex flex-wrap gap-2">
          {before && (
            <Button
              size="compact-xs"
              variant="light"
              leftSection={<IconArrowLeft size={12} />}
              disabled={busy}
              onClick={() => onMove(before)}
            >
              {t(`statuses.${before}`)}
            </Button>
          )}
          {after && (
            <DisabledReason reason={after === "done" && task.blocked ? t("blockedInfo") : null}>
              <Button
                size="compact-xs"
                variant="light"
                rightSection={<IconArrowRight size={12} />}
                disabled={busy || (after === "done" && task.blocked)}
                onClick={() => onMove(after)}
              >
                {t(`statuses.${after}`)}
              </Button>
            </DisabledReason>
          )}
        </div>
      )}
    </div>
  );
}
