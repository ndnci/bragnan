"use client";

import { Loader } from "@mantine/core";
import { IconArrowNarrowRight } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { Asked } from "./Asked";

/** The request on screen in a thread whose answers are cut short: its answer is whole, beside. */
export function Beside({ runId, question, busy }: { runId: string; question: string; busy: boolean }) {
  const t = useTranslations("thread");
  return (
    <div className="thread-exchange">
      <Asked runId={runId} question={question} busy={busy} />
      <p className="thread-beside">
        {t("beside")}
        {busy ? (
          <Loader size={13} color="accent" aria-hidden="true" />
        ) : (
          <IconArrowNarrowRight size={16} className="request-flip" aria-hidden="true" />
        )}
      </p>
    </div>
  );
}
