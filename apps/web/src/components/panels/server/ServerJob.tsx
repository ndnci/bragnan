"use client";

import { Button, Loader, PasswordInput } from "@mantine/core";
import { Terminal } from "@/components/Terminal";
import { Alert } from "@/components/Alert";
import { Notice } from "@/components/Notice";
import { SubmitButton } from "@/components/Explain";
import { IconCircleCheck, IconCircleDashed } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState, type ReactNode } from "react";
import { FormActions, FormModal } from "@/components/FormModal";
import { useServer, useServerJobLog, useStartServerJob, type ServerAction, type ServerJob } from "@/lib/api";
import { backupTime } from "@/lib/backups";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useMoment } from "@/lib/time";

const updateSteps = ["verifying", "downloading", "finishing", "backing_up", "starting"] as const;
const restoreSteps = ["verifying", "finishing", "backing_up", "restoring", "starting"] as const;
/** With the version that made the backup, which comes first. */
const restoreVersionSteps = [
  "verifying",
  "downloading",
  "finishing",
  "backing_up",
  "restoring",
  "starting",
] as const;
/** What stops Bragnan: its page follows it to the end by itself (ServerState). */
const restartSteps = ["finishing", "starting"] as const;

/** A job's own title: "Update to 0.3.0", "Back up", "Install the antivirus"… */
export function useJobTitle() {
  const t = useTranslations("server.job");
  const tp = useTranslations("server.parts");
  const moment = useMoment();
  const tm = useTranslations("server.memory");
  return (a: ServerAction) => {
    switch (a.kind) {
      case "update":
        return t("update", { version: a.version });
      case "backup":
        return t("backup");
      case "restore":
        return t("restore", { date: moment(backupTime(a.file)) });
      case "install":
        return t("install", { part: tp(`${a.component}.name`) });
      case "uninstall":
        return t("uninstall", { part: tp(`${a.component}.name`) });
      case "main_domain":
        return t("mainDomain", { domain: a.domain });
      case "memory":
        return t("memory", {
          part:
            a.service === "api" || a.service === "worker" || a.service === "web"
              ? tm(`${a.service}.name`)
              : tp(`${a.service}.name`),
        });
      case "restart":
        return t("restart");
      case "reboot":
        return t("reboot");
    }
  };
}

/** What a step of a job is, in words. */
export function useJobStep() {
  const t = useTranslations("server.job");
  /** Checking a backup and coming back from it are not what an update says of them. */
  return (job: ServerJob, step: string) =>
    t(
      job.action.kind === "restore" &&
        (step === "verifying" || step === "downloading" || step === "going_back")
        ? `restoring.${step}`
        : `steps.${step}`,
    );
}

/**
 * Asks the manager for one action: a window that says what will happen, asks for the password when
 * the sign-in is not recent, then follows the job until it is done.
 */
export function ServerJobModal({
  action,
  onClose,
  blocked,
  children,
}: {
  /** The action to confirm; null: closed. */
  action: ServerAction | null;
  onClose: () => void;
  /** Why it cannot start as it is chosen, when the action has a choice. */
  blocked?: string | null;
  /** What will happen, shown before it starts. */
  children?: ReactNode;
}) {
  const title = useJobTitle();
  return (
    <FormModal opened={action !== null} onClose={onClose} title={action ? title(action) : ""} guarded>
      {action && (
        <JobFlow action={action} onClose={onClose} blocked={blocked}>
          {children}
        </JobFlow>
      )}
    </FormModal>
  );
}

function JobFlow({
  action,
  onClose,
  blocked,
  children,
}: {
  action: ServerAction;
  onClose: () => void;
  blocked?: string | null;
  children?: ReactNode;
}) {
  const t = useTranslations("server.job");
  const tc = useTranslations();
  const server = useServer();
  const start = useStartServerJob();
  const [password, setPassword] = useState("");
  const [started, setStarted] = useState<ServerJob | null>(null);
  const info = server.data;
  // The machine may do more than run Bragnan: its restart asks every time.
  // Going back replaces what everyone has.
  const always = action.kind === "reboot" || action.kind === "restore";
  const asks = Boolean(info?.has_password && (info.needs_password || always));
  const errs = fieldErrors(start.error, tc);

  if (started) {
    const job = info?.status?.job?.id === started.id ? info.status.job : started;
    return <JobProgress job={job} onClose={onClose} />;
  }
  if (info && info.needs_password && !info.has_password)
    return (
      <div className="flex flex-col gap-4">
        <p className="m-0 text-sm">{t("signInAgain")}</p>
        <FormActions onCancel={onClose}>{null}</FormActions>
      </div>
    );
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        start.mutate({ action, password: asks ? password : null }, { onSuccess: (job) => setStarted(job) });
      }}
    >
      {children}
      {asks && (
        <PasswordInput
          label={t("password")}
          description={t("passwordWhy")}
          autoComplete="current-password"
          value={password}
          onChange={(e) => setPassword(e.currentTarget.value)}
          error={errs.password}
          data-autofocus
          required
        />
      )}
      {start.isError && !errs.password && <Alert color="red">{errorMessage(start.error, tc)}</Alert>}
      <FormActions onCancel={onClose}>
        <SubmitButton
          loading={start.isPending}
          disabled={Boolean(blocked) || (asks && !password)}
          reason={blocked ?? undefined}
        >
          {/* A value is saved; anything else is something that runs. */}
          {action.kind === "memory" ? tc("common.save") : t("start")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** Where a job is, step by step, with what the installer prints. */
export function JobProgress({ job, onClose }: { job: ServerJob; onClose: () => void }) {
  const t = useTranslations("server.job");
  const running = job.state === "running";
  const log = useServerJobLog(true);
  // The API and the worker hold what is under way: it finishes first, as when all of Bragnan restarts.
  const restarts =
    job.action.kind === "restart" ||
    job.action.kind === "reboot" ||
    (job.action.kind === "memory" && (job.action.service === "api" || job.action.service === "worker"));
  const restores = job.action.kind === "restore";
  const steps: string[] =
    job.action.kind === "update"
      ? [...updateSteps]
      : restores
        ? [...(job.action.kind === "restore" && job.action.with_version ? restoreVersionSteps : restoreSteps)]
        : restarts
          ? [...restartSteps]
          : [];
  const stepOf = useJobStep();
  const say = (step: string) => stepOf(job, step);
  if (job.step === "going_back") steps.push("going_back");
  const at = steps.indexOf(job.step);
  const said = (log.data ?? "").trim();

  return (
    <div className="flex flex-col gap-4" aria-live="polite">
      {running ? (
        <p className="m-0 flex items-center gap-2 text-sm font-medium" role="status">
          <Loader size={16} />
          {say(job.step)}
        </p>
      ) : (
        <Notice tone={job.state === "done" ? "ok" : "danger"} role="status">
          {job.state === "done" ? t("done") : t("failed")}
        </Notice>
      )}
      {steps.length > 0 && (
        <ol className="m-0 flex list-none flex-col gap-1 p-0 text-sm">
          {steps.map((s, i) => (
            <li key={s} className={`flex items-center gap-2 ${i > at && running ? "text-muted" : ""}`}>
              {i < at || (!running && job.state === "done") ? (
                <IconCircleCheck size={14} className="text-ok" aria-hidden="true" />
              ) : i === at && running ? (
                <Loader size={12} />
              ) : (
                <IconCircleDashed size={14} aria-hidden="true" />
              )}
              {say(s)}
            </li>
          ))}
        </ol>
      )}
      {job.error && <Alert color="red">{job.error}</Alert>}
      {said && <Terminal title={t("log")} text={log.data ?? ""} />}
      {running && (restarts || restores || job.action.kind === "update") && (
        <p className="m-0 text-xs text-muted">{t("restartNote")}</p>
      )}
      <div className="flex justify-end gap-2">
        {!running && (restores || job.action.kind === "update") && job.state === "done" ? (
          <Button onClick={() => window.location.reload()}>{t("reload")}</Button>
        ) : (
          <Button variant={running ? "default" : "filled"} onClick={onClose}>
            {running ? t("hide") : t("close")}
          </Button>
        )}
      </div>
    </div>
  );
}
