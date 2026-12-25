"use client";

import { useTranslations } from "next-intl";
import { MessageTools, useMessageMenu } from "./MessageMenu";

/** What the person asked, as their message in a thread or over its answer, with what can be done with it. */
export function Asked({
  runId,
  question,
  busy,
}: {
  runId: string;
  question: string;
  /** It is not over. */
  busy: boolean;
}) {
  const t = useTranslations("run");
  const { press, ...menu } = useMessageMenu();
  return (
    <div className="asked">
      <MessageTools runId={runId} question={question} busy={busy} menu={menu} />
      <div className="answer-asked" data-held {...press}>
        <span className="sr-only">{t("you")}: </span>
        <p className="m-0" dir="auto">
          {question}
        </p>
      </div>
    </div>
  );
}
