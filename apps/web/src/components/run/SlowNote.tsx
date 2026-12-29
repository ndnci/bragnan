"use client";

import { Button } from "@mantine/core";
import { useNow, useTranslations } from "next-intl";
import { useCan } from "@/lib/access";
import { useReportSlow, useRunLimits } from "@/lib/api";
import { isSlow } from "@/lib/serverWork";
import { useUi } from "@/lib/store";
import { useNotify } from "../panels/ui";
import { BlockedNote } from "./BlockedNote";
import { Explained } from "../Explain";

/** A request that takes far longer than it should: whom to tell, or where to look for who runs the server. */
export function SlowNote({ runId, phase }: { runId: string; phase: string }) {
  const tips = useTranslations("tips");
  const t = useTranslations("work.slow");
  const run = useRunLimits(runId, true).data;
  const now = useNow({ updateInterval: 30_000 });
  const runs = useCan("server");
  const openSettings = useUi((s) => s.openSettings);
  const report = useReportSlow();
  const notify = useNotify();
  // It says what it waits for as soon as that is known, without waiting to be late.
  if (run?.status === "queued" && phase === "queued" && run.waits)
    return <BlockedNote blocked={run.waits} since={run.created_at} className="mt-2" />;
  // Asked for every few seconds: once it has started, an older answer that says it waits is not told.
  if (!run || run.status !== phase || !isSlow({ ...run, research: researching(run.research) }, now.getTime()))
    return null;
  return (
    <div className="mt-2 text-start text-xs text-muted" data-testid="slow-note">
      <p className="m-0">{t(run.status === "queued" ? "waiting" : "long")}</p>
      {runs ? (
        <Explained info={tips("slow.look")}>
          <Button
            className="mt-2"
            size="compact-sm"
            radius="xl"
            variant="light"
            onClick={() => openSettings("work")}
          >
            {t("look")}
          </Button>
        </Explained>
      ) : report.isSuccess ? (
        <p className="m-0 mt-2">{t("told")}</p>
      ) : (
        <Explained info={tips("slow.tell")}>
          <Button
            className="mt-2"
            size="compact-sm"
            radius="xl"
            variant="light"
            loading={report.isPending}
            onClick={() => report.mutate(runId, { onError: notify.error })}
          >
            {t("tell")}
          </Button>
        </Explained>
      )}
    </div>
  );
}

const researching = (research: string | null | undefined) => research === "person" || research === "agent";
