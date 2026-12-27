"use client";

import { Button, Loader } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconPlayerStop } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCancelRun } from "@/lib/api";
import { isTerminal, type RunView } from "@/lib/runStream";
import { useNotify } from "./panels/ui";

/** How a question asked from a screen goes, whose answer is shown there: at work, stopped, or failed. */
export function AskProgress({
  id,
  run,
  working,
  failed,
  stopped,
}: {
  id: string;
  run: RunView;
  working: string;
  /** What did not work, and what is said once it is stopped: a search when nothing is given. */
  failed?: string;
  stopped?: string | null;
}) {
  const t = useTranslations("allRequests");
  const over = stopped === undefined ? t("stopped") : stopped;
  const notify = useNotify();
  const stop = useCancelRun();
  return (
    <>
      {!isTerminal(run.phase) && (
        <div className="flex items-center gap-3 text-sm text-muted">
          <Loader size={16} aria-hidden="true" />
          <span role="status" className="flex-1">
            {run.cancelRequested ? t("stopping") : working}
          </span>
          <Button
            size="xs"
            variant="default"
            leftSection={<IconPlayerStop size={14} aria-hidden="true" />}
            loading={stop.isPending || run.cancelRequested}
            onClick={() => stop.mutate(id, { onError: notify.error })}
          >
            {t("stop")}
          </Button>
        </div>
      )}
      {run.phase === "failed" && (
        <Alert color="red" variant="light" title={failed ?? t("findFailed")}>
          {run.error?.message}
        </Alert>
      )}
      {run.phase === "cancelled" && over && <p className="m-0 text-sm text-muted">{over}</p>}
    </>
  );
}
