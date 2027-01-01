"use client";

import { Button } from "@mantine/core";
import { IconRun } from "@tabler/icons-react";
import { useNow, useTranslations } from "next-intl";
import { offersFast } from "@bragnan/client/requestLimits";
import { workedSeconds } from "@bragnan/client/work";
import { useCan, useOffered } from "@/lib/access";
import { useReportSlow, useRunLimits, useSetRunLimits } from "@/lib/api";
import type { RunView } from "@/lib/runStream";
import { isSlow } from "@/lib/serverWork";
import { useUi } from "@/lib/store";
import { useNotify } from "../panels/ui";
import { BlockedNote } from "./BlockedNote";
import { Explained } from "../Explain";

/** A request that takes far longer than it should: whom to tell, or where to look for who runs the server. */
export function SlowNote({
  runId,
  phase,
  work,
  queuedAt,
}: { runId: string } & Pick<RunView, "phase" | "work" | "queuedAt">) {
  const tips = useTranslations("tips");
  const t = useTranslations("work.slow");
  const run = useRunLimits(runId, true).data;
  const now = useNow({ updateInterval: 30_000 });
  const runs = useCan("server");
  const openSettings = useUi((s) => s.openSettings);
  const report = useReportSlow();
  const notify = useNotify();
  const tf = useTranslations("fast.late");
  const mayHurry = useOffered("fast");
  const hurry = useSetRunLimits();
  // It says what it waits for as soon as that is known, without waiting to be late.
  if (run?.status === "queued" && phase === "queued" && run.waits)
    return <BlockedNote blocked={run.waits} since={queuedAt ?? run.created_at} className="mt-2" />;
  // Asked for every few seconds: once it has started, an older answer that says it waits is not told.
  if (!run || run.status !== phase) return null;
  // Said first: it is what helps the person now, whatever makes it long (ADR-0286).
  if (mayHurry && offersFast(run))
    return (
      <div className="mt-2 text-start text-xs text-muted" data-testid="fast-offer">
        <p className="m-0">{tf("said", { minutes: run.worked_min })}</p>
        <Explained info={tips("slow.fast")}>
          <Button
            className="mt-2"
            size="compact-sm"
            radius="xl"
            variant="light"
            leftSection={<IconRun size={14} aria-hidden="true" />}
            loading={hurry.isPending}
            onClick={() => hurry.mutate({ id: runId, change: { fast: true } }, { onError: notify.error })}
          >
            {tf("do")}
          </Button>
        </Explained>
      </div>
    );
  const soFar = {
    status: run.status,
    research: researching(run.research),
    worked: workedSeconds(work, now.getTime()),
    queuedAt,
  };
  if (!isSlow(soFar, now.getTime())) return null;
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
