"use client";

import { useTranslations } from "next-intl";
import type { OtherRequest } from "@bragnan/client/urgent";
import { HandedBy } from "./HandedBy";
import { MessageTools, useMessageMenu } from "./MessageMenu";

/** What the person asked, as their message in a thread or over its answer, with what can be done with it. */
export function Asked({
  runId,
  question,
  busy,
  handedBy = null,
}: {
  runId: string;
  question: string;
  /** It is not over. */
  busy: boolean;
  /** The request that wrote these words instead of the person. */
  handedBy?: OtherRequest | null;
}) {
  const t = useTranslations("run");
  const { press, ...menu } = useMessageMenu();
  return (
    <>
      <HandedBy by={handedBy} />
      <div className="asked">
        <MessageTools runId={runId} question={question} busy={busy} menu={menu} />
        {/* Files alone, or the part of a helper, which nobody wrote here: no empty message. */}
        {question.trim() !== "" && (
          <div className="answer-asked" data-held {...press}>
            <span className="sr-only">{t(handedBy ? "agent" : "you")}: </span>
            <p className="m-0" dir="auto">
              {question}
            </p>
          </div>
        )}
      </div>
    </>
  );
}
