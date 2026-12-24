"use client";

import { Alert, Button, Stepper } from "@mantine/core";
import { IconAlertTriangle, IconArrowBackUp, IconDeviceFloppy, IconFileImport } from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useEffect, useRef } from "react";
import { useUndoAgentImport, type AgentImport } from "@/lib/api";
import { confirmAction } from "@/lib/confirm";
import { useUi } from "@/lib/store";
import { Card, useNotify } from "../ui";

/** Takes away everything an import brought, once it is confirmed (ADR-0136). */
export function UndoButton({ item }: { item: AgentImport }) {
  const t = useTranslations("agentImports");
  const notify = useNotify();
  const undo = useUndoAgentImport();
  const ask = async () => {
    const platform = t(`platforms.${item.platform}`);
    if (
      await confirmAction({
        title: t("undo.title", { platform }),
        message: t("undo.message"),
        confirmLabel: t("undo.confirm"),
      })
    )
      undo.mutate(item.id, { onError: notify.error });
  };
  return (
    <Button
      size="xs"
      variant="subtle"
      color="red"
      leftSection={<IconArrowBackUp size={14} />}
      loading={undo.isPending}
      onClick={() => void ask()}
    >
      {t("undo.button")}
    </Button>
  );
}

/** An import that could not be undone. */
export function NotUndone({ item }: { item: AgentImport }) {
  const t = useTranslations("agentImports.undo");
  if (!item.undo_error) return null;
  return (
    <Alert color="red" icon={<IconAlertTriangle size={16} />}>
      {t("failed")}
    </Alert>
  );
}

/** An import being undone, then undone: its archive can be imported again. */
export function UndoneImport({
  item,
  onAgain,
  starting,
}: {
  item: AgentImport;
  onAgain: () => void;
  starting: boolean;
}) {
  const t = useTranslations("agentImports");
  const go = useUi((s) => s.go);
  const qc = useQueryClient();
  const platform = t(`platforms.${item.platform}`);
  const undoing = item.status === "undoing";
  const was = useRef(undoing);
  // What every other screen shows of it is gone.
  useEffect(() => {
    if (was.current && !undoing) void qc.invalidateQueries();
    was.current = undoing;
  }, [undoing, qc]);
  if (undoing)
    return (
      <Card id="agent-import-undoing" title={t("undo.running", { platform })} intro={t("undo.closable")}>
        <Stepper
          active={item.undo_backup_id ? 1 : 0}
          orientation="vertical"
          size="sm"
          iconSize={34}
          allowNextStepsSelect={false}
          classNames={{ step: "cursor-default", stepLabel: "flex min-h-[34px] items-center" }}
        >
          <Stepper.Step
            label={t("undo.steps.backup")}
            loading={!item.undo_backup_id}
            icon={<IconDeviceFloppy size={18} aria-hidden="true" />}
            allowStepSelect={false}
          />
          <Stepper.Step
            label={t("undo.steps.undo")}
            loading={Boolean(item.undo_backup_id)}
            icon={<IconArrowBackUp size={18} aria-hidden="true" />}
            allowStepSelect={false}
          />
        </Stepper>
      </Card>
    );
  return (
    <Card id="agent-import-undone" title={t("undo.done", { platform })} intro={t("undo.doneHint")}>
      <div className="flex flex-wrap gap-2">
        {item.archive_bytes != null && (
          <Button leftSection={<IconFileImport size={16} />} loading={starting} onClick={onAgain}>
            {t("undo.again")}
          </Button>
        )}
        <Button variant="default" onClick={() => go({ panel: "account", section: "backups" })}>
          {t("undo.backups")}
        </Button>
      </div>
    </Card>
  );
}
