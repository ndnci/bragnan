"use client";

import { changesOf, underWay } from "@bragnan/client/backups";
import { Alert, Button, Loader, Modal, PasswordInput, Stepper } from "@mantine/core";
import { useMediaQuery } from "@mantine/hooks";
import {
  IconAlertTriangle,
  IconCircleCheck,
  IconDeviceFloppy,
  IconHistory,
  IconMinus,
  IconPencil,
  IconPlus,
  IconRestore,
  IconX,
} from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { SubmitButton } from "@/components/Explain";
import { FormActions, FormModal } from "@/components/FormModal";
import { useMemberBackups, useRestoreMemberBackup, type MemberBackup, type MemberRestore } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useMoment, useRelativeTime } from "@/lib/time";

/** Says what going back does, asks for the password when the sign-in is not recent, then starts it. */
export function AskGoBack({
  backup,
  onClose,
  onStarted,
}: {
  backup: MemberBackup | null;
  onClose: () => void;
  onStarted: () => void;
}) {
  const t = useTranslations("memberBackups.ask");
  const moment = useMoment();
  return (
    <FormModal
      opened={backup !== null}
      onClose={onClose}
      title={backup ? t("title", { date: moment(backup.created_at) }) : ""}
      guarded
    >
      {backup && <AskForm backup={backup} onClose={onClose} onStarted={onStarted} />}
    </FormModal>
  );
}

function AskForm({
  backup,
  onClose,
  onStarted,
}: {
  backup: MemberBackup;
  onClose: () => void;
  onStarted: () => void;
}) {
  const t = useTranslations("memberBackups.ask");
  const tc = useTranslations();
  const { data } = useMemberBackups();
  const restore = useRestoreMemberBackup();
  const [password, setPassword] = useState("");
  const asks = Boolean(data?.needs_password && data.has_password);
  const errs = fieldErrors(restore.error, tc);
  if (data?.needs_password && !data.has_password)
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
        restore.mutate({ id: backup.id, password: asks ? password : null }, { onSuccess: onStarted });
      }}
    >
      <p className="m-0 text-sm">{t("intro")}</p>
      <ul className="m-0 flex list-none flex-col gap-2 p-0 text-sm">
        <li className="flex items-start gap-2">
          <IconPlus size={16} className="mt-0.5 shrink-0 text-ok" aria-hidden="true" />
          {t("back")}
        </li>
        <li className="flex items-start gap-2">
          <IconPencil size={16} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
          {t("changed")}
        </li>
        <li className="flex items-start gap-2">
          <IconMinus size={16} className="mt-0.5 shrink-0 text-danger" aria-hidden="true" />
          {t("removed")}
        </li>
      </ul>
      <Alert color="green" icon={<IconDeviceFloppy size={18} />}>
        {t("safe")}
      </Alert>
      <p className="m-0 text-xs text-muted">{t("wait")}</p>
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
      {restore.isError && !errs.password && <Alert color="red">{errorMessage(restore.error, tc)}</Alert>}
      <FormActions onCancel={onClose}>
        <SubmitButton loading={restore.isPending} disabled={asks && !password}>
          {t("confirm")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** Two steps, live: the present is backed up, then everything is put back. */
export function GoingBack({
  last,
  opened,
  onClose,
}: {
  last: MemberRestore;
  opened: boolean;
  onClose: () => void;
}) {
  const t = useTranslations("memberBackups.going");
  const tr = useTranslations("memberBackups.reasons");
  const tc = useTranslations("common");
  const moment = useMoment();
  const ago = useRelativeTime();
  const phone = useMediaQuery("(max-width: 48em)");
  const qc = useQueryClient();
  const running = underWay(last);
  const was = useRef(running);
  // Everything any screen shows may have changed.
  useEffect(() => {
    if (was.current && !running) void qc.invalidateQueries();
    was.current = running;
  }, [running, qc]);
  const failed = last.status === "failed";
  const done = last.status === "done";
  // Failed before the present had its backup, or while putting back.
  const at = done ? 2 : last.before_id ? 1 : 0;
  const mark = (step: number, Mark: typeof IconRestore) =>
    failed && at === step ? <IconX size={18} /> : <Mark size={18} aria-hidden="true" />;
  return (
    <Modal
      opened={opened}
      onClose={onClose}
      fullScreen={phone}
      title={t(running ? "title" : failed ? "titleFailed" : "titleDone", { date: moment(last.backup_at) })}
      closeButtonProps={{ "aria-label": tc("close") }}
    >
      <div className="flex flex-col gap-5" data-testid="going-back" aria-live="polite">
        <Stepper
          active={at}
          orientation="vertical"
          size="sm"
          iconSize={34}
          allowNextStepsSelect={false}
          classNames={{ step: "cursor-default", stepLabel: "flex min-h-[34px] items-center" }}
        >
          <Stepper.Step
            label={t("saving")}
            loading={running && at === 0}
            color={failed && at === 0 ? "red" : undefined}
            icon={mark(0, IconDeviceFloppy)}
            allowStepSelect={false}
          />
          <Stepper.Step
            label={t("running")}
            loading={running && at === 1}
            color={failed && at === 1 ? "red" : undefined}
            icon={mark(1, IconRestore)}
            allowStepSelect={false}
          />
        </Stepper>
        {running && <p className="m-0 text-xs text-muted">{t("closable")}</p>}
        {failed && <WhyNot last={last} />}
        {done && (
          <Alert color="green" icon={<IconCircleCheck size={18} />}>
            <Changes last={last} />
            {last.finished_at && (
              <p className="m-0 mt-2 text-xs">
                {t("comeBack", { reason: tr("before_restore"), time: ago(last.finished_at) })}
              </p>
            )}
          </Alert>
        )}
        <div className="flex justify-end">
          <Button variant={done ? "filled" : "default"} onClick={onClose}>
            {tc("close")}
          </Button>
        </div>
      </div>
    </Modal>
  );
}

function WhyNot({ last }: { last: MemberRestore }) {
  const t = useTranslations("memberBackups.going");
  const all = useTranslations();
  const why =
    last.error && all.has(`errors.fields.${last.error}`) ? all(`errors.fields.${last.error}`) : null;
  return (
    <Alert color="red" icon={<IconAlertTriangle size={16} />}>
      {[why, t("nothingChanged")].filter(Boolean).join(" ")}
    </Alert>
  );
}

function Changes({ last }: { last: MemberRestore }) {
  const t = useTranslations("memberBackups.going");
  const all = changesOf(last.report);
  const said = (["back", "changed", "removed"] as const).filter((k) => all[k] > 0);
  if (said.length === 0) return t("same");
  return (
    <ul className="m-0 flex list-none flex-col gap-1 p-0 text-[13px]">
      {said.map((k) => (
        <li key={k}>{t(k, { count: all[k] })}</li>
      ))}
    </ul>
  );
}

/** The last time, while it goes on and for a day after. */
export function LastGoBack({ last, onShow }: { last: MemberRestore; onShow: () => void }) {
  const t = useTranslations("memberBackups.going");
  const moment = useMoment();
  const [now] = useState(() => Date.now());
  const running = underWay(last);
  const failed = last.status === "failed";
  if (!running && last.finished_at && now - new Date(last.finished_at).getTime() > 24 * 3600 * 1000)
    return null;
  return (
    <Alert
      color={running ? "blue" : failed ? "red" : "green"}
      icon={
        running ? <Loader size={18} /> : failed ? <IconAlertTriangle size={18} /> : <IconHistory size={18} />
      }
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span role="status">
          {t(running ? "title" : failed ? "titleFailed" : "titleDone", { date: moment(last.backup_at) })}
        </span>
        <Button size="xs" variant="default" onClick={onShow}>
          {t("show")}
        </Button>
      </div>
    </Alert>
  );
}
