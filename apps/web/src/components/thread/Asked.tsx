"use client";

import type { OtherRequest } from "@bragnan/client/urgent";
import { useTranslations } from "next-intl";
import { useContext } from "react";
import { KeptAsSaid, useEditMessage, useIsEdited } from "@/lib/versions";
import { FirstNote } from "./FirstNote";
import { HandedBy } from "./HandedBy";
import { Marks } from "./Marks";
import { MessageTools, useMessageMenu, type Again } from "./MessageMenu";
import { MessageVersions } from "./MessageVersions";

/** What the person asked, as their message in a thread or over its answer, with what can be done with it. */
export function Asked({
  runId,
  question,
  busy,
  handedBy = null,
  again,
  marks = true,
}: {
  runId: string;
  question: string;
  /** It is not over. */
  busy: boolean;
  /** The request that wrote these words instead of the person. */
  handedBy?: OtherRequest | null;
  again?: Again;
  /** What the request works with is read and shown: not for one that is far from the screen. */
  marks?: boolean;
}) {
  const t = useTranslations("run");
  const { press, ...menu } = useMessageMenu();
  const edit = useEditMessage(runId);
  const edited = useIsEdited(runId);
  const kept = useContext(KeptAsSaid);
  return (
    <>
      <HandedBy by={handedBy} />
      {marks && <Marks runId={runId} />}
      <div className="asked" data-edited={edited || undefined}>
        <span className="asked-side">
          <MessageTools
            runId={runId}
            question={question}
            busy={busy}
            menu={menu}
            onEdit={handedBy || kept ? undefined : edit}
            again={again}
          />
          <MessageVersions runId={runId} />
        </span>
        {/* Files alone, or the part of a helper, which nobody wrote here: no empty message. */}
        {question.trim() !== "" && (
          <div className="asked-words">
            <div className="answer-asked" data-held {...press}>
              <span className="sr-only">{t(handedBy ? "agent" : "you")}: </span>
              <p className="m-0" dir="auto">
                {question}
              </p>
            </div>
          </div>
        )}
      </div>
      {busy && !handedBy && <FirstNote runId={runId} className="ms-auto mt-2" />}
    </>
  );
}
