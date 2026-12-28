"use client";

import { IconBolt } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useRunLimits, useSetUrgent } from "@/lib/api";
import { AdviceCard } from "../AdviceCard";
import { useNotify } from "../panels/ui";

/**
 * Their words say that it cannot wait, and other requests of theirs work: it can go first, if they want (ADR-0230).
 * Under their message, while it is not over.
 */
export function FirstNote({ runId, className = "" }: { runId: string; className?: string }) {
  const t = useTranslations("advice.urgent");
  const run = useRunLimits(runId, false).data;
  const setUrgent = useSetUrgent();
  const notify = useNotify();
  if (run?.advice !== "urgent" || run.urgent) return null;
  return (
    <AdviceCard
      note={`${runId}-urgent`}
      sign={IconBolt}
      action={t("action")}
      about={t("about")}
      busy={setUrgent.isPending}
      onGo={() => setUrgent.mutate({ id: runId, urgent: true }, { onError: notify.error })}
      testid="first-note"
      reveal
      className={`w-fit max-w-[min(440px,100%)] ${className}`}
    >
      {t("said")}
    </AdviceCard>
  );
}
