"use client";

import type { Schemas } from "@bragnan/sdk";
import { Button, Loader } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useTranslations } from "next-intl";
import { useCan, useOffered } from "@/lib/access";
import { useAssignables, useMe, useStartTaskWork, useStopTaskWork, useUpdateTask } from "@/lib/api";
import { useTasksAlone } from "@/lib/preferences";
import { useUi } from "@/lib/store";
import { useNotify } from "../ui";
import { WorkBadge } from "./meta";
import { Explained } from "../../Explain";

type Detail = Schemas["TaskDetail"];

/** Why it waits or was stopped, for those that have words of their own. */
const WHY = ["day_limit", "budget", "busy", "changed", "role"] as const;

/** Whether a task left to Bragnan is begun by it, without being asked again. */
export function useBegunAlone(): boolean {
  const offered = useOffered("tasks_alone");
  const allowed = useCan("automations");
  const [wanted] = useTasksAlone();
  return offered && allowed && wanted;
}

/** Where Bragnan stands with a task it does by itself (ADR-0163), and what the person can do about it. */
export function TaskWork({ detail: d }: { detail: Detail }) {
  const tips = useTranslations("tips");
  const t = useTranslations("tasks.alone");
  const me = useMe();
  const people = useAssignables();
  const possible = useBegunAlone();
  const openRequest = useUi((s) => s.openRequest);
  const start = useStartTaskWork();
  const stop = useStopTaskWork();
  const update = useUpdateTask();
  const notify = useNotify();
  const work = d.alone;
  const open = d.status === "todo" || d.status === "in_progress";
  if (!d.assignee_agent || !open || (!work && !possible)) return null;

  const mine = !work || work.user_id === me.data?.user.id;
  const asking = work?.state === "working" && work.run_status === "waiting_user";
  const state = asking ? "asking" : work?.state;
  const why = WHY.find((w) => w === work?.reason);
  const about = !work
    ? t("about.marked")
    : work.state !== "waiting"
      ? t(`about.${asking ? "asking" : work.state}`)
      : d.needs_review
        ? t("about.proposed")
        : d.blocked
          ? t("about.blocked")
          : t(`about.${work.start_on}`);
  const begin = (again: boolean) =>
    start.mutate(
      { id: d.id, start: again || !work ? "soon" : d.due_at ? work.start_on : "soon" },
      { onError: notify.error },
    );
  const request = work?.run_id;
  const conversation = work?.conversation_id;
  const read = () =>
    request && conversation && openRequest({ id: request, question: d.title, conversationId: conversation });
  const name = people.data?.find((p) => p.user_id === work?.user_id)?.display_name;

  return (
    <section
      className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3"
      aria-label={t("label")}
      data-testid="task-work"
    >
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 items-start gap-2 text-sm" aria-live="polite">
          {work?.state === "working" && !asking && <Loader className="mt-1" color="accent" size={12} />}
          <div className="min-w-0">
            <p className="m-0">{about}</p>
            {!mine && name && <p className="m-0 text-xs text-muted">{t("about.other", { name })}</p>}
          </div>
        </div>
        {state && <WorkBadge state={state} />}
      </div>
      {why && (
        <Alert color={work?.state === "waiting" ? "blue" : "yellow"} p="xs">
          {t(`why.${why}`)}
        </Alert>
      )}
      {d.can_edit && (
        <div className="flex flex-wrap justify-end gap-2">
          {mine && request && conversation && (
            <Button size="xs" variant={asking || state === "review" ? "filled" : "default"} onClick={read}>
              {asking ? t("answer") : state === "review" ? t("read") : t("open")}
            </Button>
          )}
          {(state === "waiting" || work?.state === "working") && (
            <Explained info={tips(state === "waiting" ? "task.notNow" : "task.stop")}>
              <Button
                size="xs"
                variant="default"
                loading={stop.isPending}
                onClick={() => stop.mutate(d.id, { onError: notify.error })}
              >
                {state === "waiting" ? t("notNow") : t("stop")}
              </Button>
            </Explained>
          )}
          {possible && (!work || ["review", "failed", "stopped"].includes(work.state)) && (
            <Explained info={tips(state === "review" || state === "failed" ? "task.again" : "task.begin")}>
              <Button size="xs" variant="default" loading={start.isPending} onClick={() => begin(!!request)}>
                {t(state === "review" ? "again" : state === "failed" ? "retry" : "begin")}
              </Button>
            </Explained>
          )}
          {state === "review" && !d.blocked && (
            <Button
              size="xs"
              color="green"
              variant="light"
              loading={update.isPending}
              onClick={() => update.mutate({ id: d.id, status: "done" }, { onError: notify.error })}
            >
              {t("done")}
            </Button>
          )}
        </div>
      )}
    </section>
  );
}
