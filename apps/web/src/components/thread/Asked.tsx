"use client";

import { useTranslations } from "next-intl";
import { CopyAsked } from "../answer/CopyAsked";

/** What the person asked, as their message in a thread or over its answer, with a button to copy it. */
export function Asked({ runId, question }: { runId: string; question: string }) {
  const t = useTranslations("run");
  return (
    <div className="asked">
      <CopyAsked runId={runId} question={question} />
      <div className="answer-asked">
        <span className="sr-only">{t("you")}: </span>
        <p className="m-0" dir="auto">
          {question}
        </p>
      </div>
    </div>
  );
}
