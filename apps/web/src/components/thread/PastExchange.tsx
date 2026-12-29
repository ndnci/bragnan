"use client";

import type { Ask } from "../answer/context";
import { Skeleton, UnstyledButton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { spokenText } from "@bragnan/client";
import { useTranslations } from "next-intl";
import { useMemo } from "react";
import type { Schemas } from "@bragnan/sdk";
import { useWholeQuestion } from "@/lib/api";
import { stagesOf } from "@/lib/runSteps";
import { isTerminal, useRunStream } from "@/lib/runStream";
import { AnswerBody, isAnswered } from "../answer/AnswerBody";
import { AnswerCard } from "../answer/AnswerCard";
import { Dislike } from "../answer/Dislike";
import { Attached } from "../run/Attached";
import { RunSteps } from "../run/RunSteps";
import { Checked } from "../run/Checked";
import { WorkLog } from "../run/WorkLog";
import { Asked } from "./Asked";

type Request = Schemas["TopicRequest"];

const PAST = { quiet: true };

/**
 * An exchange of a thread that is not the one the sphere speaks of: what was asked and its answer, read once
 * it is near the screen. Its details and its whole window open as the request on screen.
 */
export function PastExchange({
  request,
  height,
  onOpen,
  onAsk,
  asking,
  brief,
}: {
  request: Request;
  /** How high it was when it was last on screen: it takes that room until it is read again. */
  height?: number;
  onOpen: (request: Request, how: "show" | "answer" | "details") => void;
  onAsk: Ask;
  asking: boolean;
  /** Its first lines, and the way to the rest. */
  brief: boolean;
}) {
  const t = useTranslations("thread");
  const runId = request.run_id;
  const view = useRunStream(runId, PAST);
  const question = useWholeQuestion(runId, request.question, true);
  const { phase, steps, plan, approvals, text, check } = view;
  const stages = useMemo(
    () => stagesOf({ phase, steps, plan, approvals, text, check }),
    [phase, steps, plan, approvals, text, check],
  );
  const done = isTerminal(phase);
  const answered = isAnswered(view);
  const ready = !view.reading;
  const details = () => onOpen(request, "details");
  return (
    <div className="thread-exchange" style={ready ? undefined : { minHeight: height ?? 160 }}>
      <Asked runId={runId} question={question} busy={ready && !done} handedBy={view.handedBy} />
      <Attached runId={runId} />
      {!ready && <Waiting />}
      {ready && !done && (
        <div className="w-full shrink-0">
          <RunSteps stages={stages} onOpen={details} />
        </div>
      )}
      {ready && !brief && (
        <>
          <WorkLog view={view} />
          <Checked check={check} done={done} />
        </>
      )}
      {done && phase !== "succeeded" && (
        <Alert color={phase === "failed" ? "red" : "gray"} className="w-full">
          {t(phase === "failed" ? "failed" : "stopped")}
        </Alert>
      )}
      {ready && brief && (answered || phase === "succeeded") && (
        <UnstyledButton
          className="thread-brief"
          title={t("show")}
          onClick={() => onOpen(request, "show")}
          data-testid="thread-brief"
        >
          <span dir="auto">{spokenText(text, "…")}</span>
        </UnstyledButton>
      )}
      {ready && !brief && (answered || phase === "succeeded") && (
        <AnswerCard
          runId={runId}
          stages={stages}
          done={done}
          writing={false}
          full={false}
          onFull={() => onOpen(request, "answer")}
          onDetails={details}
          question={question}
          handedBy={view.handedBy}
          answered={answered}
          text={text}
          onTopicRequest={() => undefined}
          sent={null}
          foot={
            phase === "succeeded" &&
            answered && <Dislike question={question} over onAsk={onAsk} asking={asking} />
          }
        >
          <AnswerBody runId={runId} view={view} done={done} onAsk={onAsk} asking={asking} over />
        </AnswerCard>
      )}
    </div>
  );
}

/** Lines where the answer comes. */
export function Waiting() {
  return (
    <div className="w-full" aria-hidden="true">
      <Skeleton height={12} radius="xl" />
      <Skeleton height={12} mt={10} radius="xl" />
      <Skeleton height={12} mt={10} width="62%" radius="xl" />
    </div>
  );
}
