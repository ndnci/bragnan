"use client";

import { Button } from "@mantine/core";
import { IconArrowLeft, IconArrowRight } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useUpdateTask } from "@/lib/api";
import { DisabledReason } from "../../Explain";
import { Empty, useNotify } from "../ui";
import { TaskMeta, type Task } from "./meta";

const COLUMNS = ["todo", "in_progress", "done"] as const;
type Column = (typeof COLUMNS)[number];

/** Kanban: three columns; each card moves one column at a time with labelled buttons. */
export function Board({ tasks, onOpen }: { tasks: Task[]; onOpen: (id: string) => void }) {
  const t = useTranslations("tasks");
  return (
    <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
      {COLUMNS.map((col) => {
        const items = tasks.filter((x) => x.status === col);
        return (
          <section
            key={col}
            className="flex min-w-0 flex-col gap-2 rounded-2xl border border-line bg-bg p-3"
            aria-labelledby={`board-${col}`}
          >
            <h3
              id={`board-${col}`}
              className="m-0 flex items-center justify-between text-[13px] font-semibold"
            >
              {t(`statuses.${col}`)}
              <span className="text-xs font-normal text-muted">{items.length}</span>
            </h3>
            {items.length === 0 ? (
              <Empty>{t("columnEmpty")}</Empty>
            ) : (
              <ul className="m-0 flex list-none flex-col gap-2 p-0">
                {items.map((task) => (
                  <Card key={task.id} task={task} column={col} onOpen={onOpen} />
                ))}
              </ul>
            )}
          </section>
        );
      })}
    </div>
  );
}

function Card({ task, column, onOpen }: { task: Task; column: Column; onOpen: (id: string) => void }) {
  const t = useTranslations("tasks");
  const update = useUpdateTask();
  const notify = useNotify();
  const i = COLUMNS.indexOf(column);
  const prev = i > 0 ? COLUMNS[i - 1] : null;
  const next = i < COLUMNS.length - 1 ? COLUMNS[i + 1] : null;
  const move = (status: Column) => update.mutate({ id: task.id, status }, { onError: notify.error });
  return (
    <li className="flex flex-col gap-2 rounded-xl bg-surface px-3 py-2">
      <button type="button" className="cursor-pointer text-start" onClick={() => onOpen(task.id)}>
        <span className="block text-sm">{task.title}</span>
        <TaskMeta task={task} />
      </button>
      {task.can_edit && (
        <div className="flex flex-wrap gap-2">
          {prev && (
            <Button
              size="compact-xs"
              variant="light"
              leftSection={<IconArrowLeft size={12} />}
              disabled={update.isPending}
              onClick={() => move(prev)}
            >
              {t(`statuses.${prev}`)}
            </Button>
          )}
          {next && (
            <DisabledReason reason={next === "done" && task.blocked ? t("blockedInfo") : null}>
              <Button
                size="compact-xs"
                variant="light"
                rightSection={<IconArrowRight size={12} />}
                disabled={update.isPending || (next === "done" && task.blocked)}
                onClick={() => move(next)}
              >
                {t(`statuses.${next}`)}
              </Button>
            </DisabledReason>
          )}
        </div>
      )}
    </li>
  );
}
