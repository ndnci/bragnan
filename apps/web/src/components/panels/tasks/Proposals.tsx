"use client";

import { Button } from "@mantine/core";
import { IconRobot } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useDeleteTask, useTasks, useUpdateTask } from "@/lib/api";
import { Card, useNotify } from "../ui";
import { TaskMeta } from "./meta";

/** Tasks the agent added without being asked: nothing happens until the user accepts them. */
export function Proposals({ onOpen }: { onOpen: (id: string) => void }) {
  const t = useTranslations("tasks");
  const proposals = useTasks({ place: "all", review: true, status: "todo,in_progress" });
  const update = useUpdateTask();
  const remove = useDeleteTask();
  const notify = useNotify();
  if (!proposals.data || proposals.data.length === 0) return null;
  return (
    <Card id="proposals-title" title={t("proposals.title")} intro={t("proposals.intro")}>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {proposals.data.map((task) => (
          <li
            key={task.id}
            className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2"
          >
            <IconRobot size={16} className="text-accent" aria-hidden="true" />
            <button
              type="button"
              className="min-w-0 flex-1 cursor-pointer text-start"
              onClick={() => onOpen(task.id)}
            >
              <span className="block text-sm">{task.title}</span>
              <TaskMeta task={task} />
            </button>
            {task.can_edit && (
              <div className="flex gap-2">
                <Button
                  size="compact-xs"
                  loading={update.isPending}
                  onClick={() =>
                    update.mutate({ id: task.id, needs_review: false }, { onError: notify.error })
                  }
                >
                  {t("proposals.accept")}
                </Button>
                <Button
                  size="compact-xs"
                  variant="default"
                  loading={remove.isPending}
                  onClick={() => remove.mutate(task.id, { onError: notify.error })}
                >
                  {t("proposals.dismiss")}
                </Button>
              </div>
            )}
          </li>
        ))}
      </ul>
    </Card>
  );
}
