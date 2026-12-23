"use client";

import { Alert, Button, Modal, Progress, Stepper } from "@mantine/core";
import {
  IconAlertTriangle,
  IconBolt,
  IconBrain,
  IconChecklist,
  IconCircleCheck,
  IconDeviceFloppy,
  IconFiles,
  IconListCheck,
  IconMessages,
  IconSchool,
  IconVault,
  IconX,
  type Icon,
} from "@tabler/icons-react";
import { useMediaQuery } from "@mantine/hooks";
import { useFormatter, useTranslations } from "next-intl";
import type { AgentImport } from "@/lib/api";
import { progressOf } from "@/lib/importCards";

const STEP_ICONS: Record<string, Icon> = {
  backup: IconDeviceFloppy,
  memory: IconBrain,
  skills: IconSchool,
  secrets: IconVault,
  files: IconFiles,
  conversations: IconMessages,
  projects: IconBolt,
  check: IconListCheck,
};

type Step = AgentImport["steps"][number];

/** The steps of an import, live. Closing the window stops nothing: the page opens it again. */
export function ImportProgress({
  item,
  opened,
  onClose,
  onRetry,
  retrying,
}: {
  item: AgentImport;
  opened: boolean;
  onClose: () => void;
  onRetry: () => void;
  retrying: boolean;
}) {
  const t = useTranslations("agentImports.steps");
  const names = useTranslations("agentImports.platforms");
  const tc = useTranslations("common");
  const phone = useMediaQuery("(max-width: 48em)");
  const running = item.status === "running";
  const failed = item.status === "failed";
  const at = item.steps.findIndex((s) => s.state !== "done");
  return (
    <Modal
      opened={opened}
      onClose={onClose}
      size="lg"
      fullScreen={phone}
      title={t(running ? "title" : failed ? "titleFailed" : "titleDone", {
        platform: names(item.platform),
      })}
      closeButtonProps={{ "aria-label": tc("close") }}
    >
      <div className="flex flex-col gap-5" data-testid="import-steps">
        <ProgressLine item={item} />
        <Stepper
          active={at < 0 ? item.steps.length : at}
          orientation="vertical"
          size="sm"
          iconSize={34}
          color={failed ? "red" : undefined}
          allowNextStepsSelect={false}
          classNames={{ step: "cursor-default" }}
        >
          {item.steps.map((s) => {
            const Mark = STEP_ICONS[s.id] ?? IconChecklist;
            return (
              <Stepper.Step
                key={s.id}
                label={t(`names.${s.id}`)}
                description={<StepLine step={s} />}
                loading={running && s.state === "running"}
                color={s.state === "failed" ? "red" : undefined}
                icon={s.state === "failed" ? <IconX size={18} /> : <Mark size={18} aria-hidden="true" />}
                allowStepSelect={false}
              />
            );
          })}
        </Stepper>
        {running && <p className="m-0 text-xs text-muted">{t("closable")}</p>}
        {failed && (
          <Alert color="red" icon={<IconAlertTriangle size={16} />}>
            {t("failed")}
          </Alert>
        )}
        {item.report?.check && <Counted check={item.report.check} some={item.report.left_out.length > 0} />}
        <div className="flex flex-wrap justify-end gap-2">
          {failed && (
            <Button loading={retrying} onClick={onRetry}>
              {tc("retry")}
            </Button>
          )}
          <Button variant={failed || running ? "default" : "filled"} onClick={onClose}>
            {running || failed ? tc("close") : t("see")}
          </Button>
        </div>
      </div>
    </Modal>
  );
}

function StepLine({ step }: { step: Step }) {
  const t = useTranslations("agentImports.steps");
  const format = useFormatter();
  if (step.state === "failed") return t("stoppedHere");
  if (step.id === "check") return t("checkHint");
  if (step.id === "backup") return t("backupHint");
  if (step.total === 0) return step.state === "waiting" ? null : t("nothing");
  return t("of", {
    done: format.number(step.state === "done" ? Math.max(step.done, step.total) : step.done),
    total: format.number(step.total),
  });
}

/** How far it is, as one bar. */
export function ProgressLine({ item }: { item: AgentImport }) {
  const t = useTranslations("agentImports.steps");
  const format = useFormatter();
  const part = item.status === "done" ? 1 : progressOf(item.steps);
  return (
    <div className="flex items-center gap-3">
      <Progress
        className="flex-1"
        value={part * 100}
        size="lg"
        radius="xl"
        color={item.status === "failed" ? "red" : undefined}
        animated={item.status === "running"}
        aria-label={t("progress")}
      />
      <b className="w-12 text-end text-[13px] tabular-nums">
        {format.number(part, { style: "percent", maximumFractionDigits: 0 })}
      </b>
    </div>
  );
}

/** What is there against what the archive holds, counted once all is done. */
export function Counted({
  check,
  some = false,
}: {
  check: NonNullable<NonNullable<AgentImport["report"]>["check"]>;
  /** Something was left aside, as they asked. */
  some?: boolean;
}) {
  const t = useTranslations("agentImports.check");
  const format = useFormatter();
  const lines = check.lines.filter((l) => l.expected > 0);
  return (
    <Alert
      color={check.whole ? "green" : "yellow"}
      icon={check.whole ? <IconCircleCheck size={18} /> : <IconAlertTriangle size={18} />}
      title={t(!check.whole ? "missing" : some ? "chosen" : "whole")}
      data-testid="import-check"
    >
      <ul className="m-0 flex list-none flex-wrap gap-x-4 gap-y-1 p-0 text-[13px]">
        {lines.map((l) => (
          <li key={l.what} className={l.there < l.expected ? "font-semibold" : undefined}>
            {t("line", {
              what: t(`what.${l.what}`),
              there: format.number(l.there),
              expected: format.number(l.expected),
            })}
          </li>
        ))}
      </ul>
      {!check.whole && <p className="m-0 mt-2 text-xs">{t("missingHint")}</p>}
    </Alert>
  );
}
