"use client";

import { Button, Loader, type ButtonProps } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconAlertTriangle,
  IconCircleCheck,
  IconCircleX,
  IconFileText,
  IconProgress,
} from "@tabler/icons-react";
import { useNow, useTranslations } from "next-intl";
import { useState } from "react";
import { FormModal } from "@/components/FormModal";
import { useServer, type ServerJob } from "@/lib/api";
import { useRelativeTime } from "@/lib/time";
import { isBefore } from "@/lib/updates";
import { JobProgress, useJobStep, useJobTitle } from "./ServerJob";

/** The job the manager runs now, or the last one it ran. */
const useJob = (): ServerJob | null => useServer().data?.status?.job ?? null;

/** Why nothing else can start on the server for now: the job that runs, by its name. */
export function useServerBusy(): string | null {
  const t = useTranslations("server.job");
  const title = useJobTitle();
  const job = useJob();
  return job?.state === "running" ? t("busy", { job: title(job.action) }) : null;
}

/** How long a job that failed is said in an alert; after that, it is only the last job. */
const FRESH = 24 * 60 * 60 * 1000;

/**
 * What the manager is doing, whoever started it and from wherever: its step, and its progress one click away,
 * also after its window was hidden or the page reloaded. What failed lately is said the same way. `last`: how the
 * last job ended is kept in sight too. `only`: jobs of this kind, once they have ended.
 */
export function RunningJob({
  last = false,
  only,
  current,
}: {
  last?: boolean;
  only?: ServerJob["action"]["kind"];
  /** The version that runs: an update to it that failed once, then done another way, is no news. */
  current?: string;
}) {
  const t = useTranslations("server.job");
  const title = useJobTitle();
  const step = useJobStep();
  const ago = useRelativeTime();
  const now = useNow({ updateInterval: 60_000 });
  const job = useJob();
  const [open, setOpen] = useState(false);
  if (!job) return null;
  const running = job.state === "running";
  const failed =
    job.state === "failed" && now.getTime() - new Date(job.finished_at ?? job.started_at).getTime() < FRESH;
  const reached =
    current !== undefined && job.action.kind === "update" && !isBefore(current, job.action.version);
  const about = running || ((!only || job.action.kind === only) && !reached);
  return (
    <>
      {about && (running || failed) ? (
        <Alert
          color={running ? "blue" : "red"}
          title={title(job.action)}
          icon={running ? <Loader size={16} /> : <IconAlertTriangle size={18} aria-hidden="true" />}
          role="status"
          data-testid="running-job"
        >
          <div className="flex flex-wrap items-center justify-between gap-3">
            <span className="min-w-0 flex-[1_1_200px]">{running ? step(job, job.step) : t("failed")}</span>
            <Button
              size="xs"
              variant="default"
              leftSection={
                running ? (
                  <IconProgress size={14} aria-hidden="true" />
                ) : (
                  <IconFileText size={14} aria-hidden="true" />
                )
              }
              onClick={() => setOpen(true)}
            >
              {t(running ? "see" : "happened")}
            </Button>
          </div>
        </Alert>
      ) : (
        last && (
          <div
            className="flex flex-wrap items-center gap-x-3 gap-y-1 px-1 text-sm text-muted"
            data-testid="last-job"
          >
            {job.state === "done" ? (
              <IconCircleCheck size={16} className="shrink-0 text-ok" aria-hidden="true" />
            ) : (
              <IconCircleX size={16} className="shrink-0" aria-hidden="true" />
            )}
            <span className="min-w-0 flex-[1_1_200px]">
              {t(job.state === "done" ? "last" : "lastFailed", {
                job: title(job.action),
                when: ago(job.finished_at ?? job.started_at),
              })}
            </span>
            <Button size="compact-xs" variant="subtle" onClick={() => setOpen(true)}>
              {t("happened")}
            </Button>
          </div>
        )
      )}
      <Progress job={job} opened={open} onClose={() => setOpen(false)} />
    </>
  );
}

/** In place of a button that cannot be used while a job runs: the progress of that job. Nothing otherwise. */
export function SeeJob(props: ButtonProps) {
  const t = useTranslations("server.job");
  const title = useJobTitle();
  const job = useJob();
  const [open, setOpen] = useState(false);
  if (!job) return null;
  return (
    <>
      {job.state === "running" && (
        <Button
          variant="default"
          leftSection={<Loader size={12} />}
          {...props}
          aria-label={`${t("see")}: ${title(job.action)}`}
          onClick={() => setOpen(true)}
        >
          {t("see")}
        </Button>
      )}
      {/* It stays open when the job ends: that is where it says how. */}
      <Progress job={job} opened={open} onClose={() => setOpen(false)} />
    </>
  );
}

function Progress({ job, opened, onClose }: { job: ServerJob; opened: boolean; onClose: () => void }) {
  const title = useJobTitle();
  return (
    <FormModal opened={opened} onClose={onClose} title={title(job.action)}>
      <JobProgress job={job} onClose={onClose} />
    </FormModal>
  );
}
