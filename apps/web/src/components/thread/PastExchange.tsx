"use client";

import type { Ask } from "../answer/context";
import { Button, Skeleton, UnstyledButton } from "@mantine/core";
import { IconRefresh } from "@tabler/icons-react";
import { Alert } from "@/components/Alert";
import { spokenText } from "@bragnan/client";
import { useTranslations } from "next-intl";
import { useMemo } from "react";
import type { Schemas } from "@bragnan/sdk";
import { useWholeQuestion } from "@/lib/api";
import { useLaunchAgain } from "@/lib/launchAgain";
import { stagesOf } from "@/lib/runSteps";
import { isTerminal, useRunStream } from "@/lib/runStream";
import { useUi } from "@/lib/store";
import { useCanEdit } from "@/lib/versions";
import { AnswerBody, isAnswered } from "../answer/AnswerBody";
import { AnswerCard } from "../answer/AnswerCard";
import { Dislike } from "../answer/Dislike";
import { Explained } from "../Explain";
import { Attached } from "../run/Attached";
import { RunSteps } from "../run/RunSteps";
import { Checked } from "../run/Checked";
import { WorkLog } from "../run/WorkLog";
import { Asked } from "./Asked";
import type { Again } from "./MessageMenu";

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
  const tm = useTranslations("message.again");
  const canEdit = useCanEdit();
  const { launch, launching } = useLaunchAgain();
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
  const relaunch = async (anew: boolean) => {
    const now = await launch(runId, anew);
    // It becomes the request on screen, which the sphere speaks of.
    if (now) useUi.getState().openRequest(now.request);
  };
  const again: Again | undefined = done
    ? {
        goesOn: phase !== "succeeded",
        anew: canEdit && !view.handedBy,
        launch: (anew) => void relaunch(anew),
      }
    : undefined;
  return (
    <div className="thread-exchange" style={ready ? undefined : { minHeight: height ?? 160 }}>
      <Asked runId={runId} question={question} busy={ready && !done} handedBy={view.handedBy} again={again} />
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
          <p className="m-0">{t(phase === "failed" ? "failed" : "stopped")}</p>
          <div className="mt-2">
            <Explained info={tm("goesOn")}>
              <Button
                size="compact-sm"
                radius="xl"
                variant="light"
                leftSection={<IconRefresh size={14} aria-hidden="true" />}
                loading={launching}
                onClick={() => void relaunch(false)}
              >
                {tm("name")}
              </Button>
            </Explained>
          </div>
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
          again={again}
          asking={asking || launching}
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
