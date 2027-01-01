"use client";

import { ActionIcon, Modal, Tooltip, UnstyledButton } from "@mantine/core";
import { useMediaQuery } from "@mantine/hooks";
import {
  IconApps,
  IconArrowDown,
  IconArrowsMaximize,
  IconArrowsMinimize,
  IconChevronsDown,
  IconChevronsUp,
  IconFileSearch,
  IconHandClick,
  IconListDetails,
  IconRefresh,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCallback, useEffect, useEffectEvent, useId, useRef, useState, type ReactNode } from "react";
import type { OtherRequest } from "@bragnan/client/urgent";
import type { Schemas } from "@bragnan/sdk";
import { useAwaited } from "@/lib/awaited";
import { useFollowEnd } from "@/lib/followEnd";
import { useStepsOpen } from "@/lib/preferences";
import type { Stage } from "@/lib/runSteps";
import { wayOfKey } from "@/lib/topicWays";
import { topicWays, type Way } from "@bragnan/client/topic";
import { useFormOpen } from "../FormModal";
import { GoalLine } from "../goals/GoalLine";
import { TopicNav, TopicStep } from "../requests/TopicNav";
import { RunSteps } from "../run/RunSteps";
import { Explained } from "../Explain";
import { Asked } from "../thread/Asked";
import type { Again } from "../thread/MessageMenu";
import { CopyAnswer } from "./CopyAnswer";
import { Waiting } from "../thread/PastExchange";

type Topic = Schemas["TopicRequests"];

/** The arrow the person just used: the next answer opens under it, at once. */
let used: Way | null = null;

/**
 * The answer of a request (ADR-0092): a card in the page, or the whole window. Once the request is
 * over, the steps it went through are at its top, shown or put away as the person last chose, for
 * every answer. While it works they are above the card, and this one only holds what is written, its
 * last words in view.
 */
export function AnswerCard({
  runId,
  stages,
  work,
  done,
  reading = false,
  writing,
  full,
  onFull,
  onDetails,
  onApp,
  question,
  handedBy,
  answered,
  text,
  topic,
  onTopicRequest,
  sent,
  foot,
  again,
  asking = false,
  children,
}: {
  runId: string;
  stages: readonly Stage[];
  /** What it did on the way, in the whole window; in the page it is above the card. */
  work?: ReactNode;
  done: boolean;
  /** What happened before is being read. */
  reading?: boolean;
  /** The answer is being written on this screen. */
  writing: boolean;
  full: boolean;
  onFull: (full: boolean) => void;
  /** Opens everything the request did. */
  onDetails: () => void;
  /** Makes an app of it, when it does something once it is written (ADR-0139). */
  onApp?: () => void;
  question: string;
  /** The request that wrote it, when it is not the person. */
  handedBy: OtherRequest | null;
  /** Something of it is written, or made. */
  answered: boolean;
  /** Its words as they were written; none when it only shows what was made. */
  text: string;
  /** The topic it is in, to go from one answer to the next in the whole window. */
  topic?: Topic;
  onTopicRequest: (request: Topic["requests"][number], full: boolean) => void;
  /** The files sent with it, under what was asked in the whole window. */
  sent: ReactNode;
  /** Under what is written, once it is over. */
  foot?: ReactNode;
  /** Launches the request again. */
  again?: Again;
  /** Something is being sent: nothing else is for now. */
  asking?: boolean;
  children: ReactNode;
}) {
  const t = useTranslations("answer");
  const tm = useTranslations("message.again");
  const [stepsOpen, setStepsOpen] = useStepsOpen();
  const stepsId = useId();
  // The live view of the browser or a form opens over the window: Escape closes it first.
  const formOpen = useFormOpen();
  const hasSteps = done && stages.length > 0;
  const { ref, ends, goTo } = useFollowEnd(writing);
  const sheet = useRef<HTMLDivElement>(null);
  const { ref: awaitedIn, hidden: awaited, goThere } = useAwaited();
  const held = useCallback(
    (el: HTMLDivElement | null) => {
      ref(el);
      awaitedIn(el);
    },
    [ref, awaitedIn],
  );
  const [arrivedBy] = useState(() => (full ? used : null));
  useEffect(() => {
    used = null;
  }, []);
  const several = !!topic && topic.requests.length > 1 && topicWays(topic.requests, runId) !== null;
  // Room for an arrow on each side of the page.
  const sides = useMediaQuery("(min-width: 760px)", true, { getInitialValueInEffect: false }) && several;
  const travel = (request: Topic["requests"][number], way: Way) => {
    used = way;
    onTopicRequest(request, true);
  };
  const onKey = useEffectEvent((e: KeyboardEvent) => {
    if (!full || !topic || formOpen) return;
    const way = wayOfKey(e, document.documentElement.dir === "rtl");
    const request = way && topicWays(topic.requests, runId)?.[way];
    if (!request) return;
    e.preventDefault();
    travel(request, way);
  });
  useEffect(() => {
    const listen = (e: KeyboardEvent) => onKey(e);
    window.addEventListener("keydown", listen);
    return () => window.removeEventListener("keydown", listen);
  }, []);

  const actions = (
    <div className="flex shrink-0 items-center gap-0.5">
      {done && text && <CopyAnswer runId={runId} text={text} name={question} sheet={sheet} />}
      {done && again && (again.goesOn || again.anew) && (
        <Explained info={tm(again.goesOn ? "goesOn" : "about")}>
          <ActionIcon
            variant="subtle"
            color="gray"
            size={32}
            radius="md"
            aria-label={tm("name")}
            loading={asking}
            onClick={() => again.launch(!again.goesOn)}
            data-testid="launch-again"
          >
            <IconRefresh size={18} stroke={1.7} aria-hidden="true" />
          </ActionIcon>
        </Explained>
      )}
      {hasSteps && (
        <Tooltip label={t(stepsOpen ? "hideSteps" : "showSteps")}>
          <ActionIcon
            variant={stepsOpen ? "light" : "subtle"}
            color={stepsOpen ? "accent" : "gray"}
            size={32}
            radius="md"
            aria-label={t("steps")}
            aria-expanded={stepsOpen}
            aria-controls={stepsId}
            onClick={() => setStepsOpen(!stepsOpen)}
          >
            <IconListDetails size={18} stroke={1.7} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      )}
      {onApp && (
        <Tooltip label={t("app.title")}>
          <ActionIcon
            variant="subtle"
            color="gray"
            size={32}
            radius="md"
            aria-label={t("app.title")}
            onClick={onApp}
          >
            <IconApps size={18} stroke={1.7} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      )}
      <Tooltip label={t("everything")}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={32}
          radius="md"
          aria-label={t("everything")}
          onClick={onDetails}
        >
          <IconFileSearch size={18} stroke={1.7} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
      <Tooltip label={t(full ? "smaller" : "fullScreen")}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={32}
          radius="md"
          aria-label={t(full ? "smaller" : "fullScreen")}
          onClick={() => onFull(!full)}
        >
          {full ? (
            <IconArrowsMinimize size={18} stroke={1.7} aria-hidden="true" />
          ) : (
            <IconArrowsMaximize size={18} stroke={1.7} aria-hidden="true" />
          )}
        </ActionIcon>
      </Tooltip>
    </div>
  );
  // It is under many lines, and the card of the request already says that something waits.
  const below = awaited > 0 && !reading && (
    <UnstyledButton className="answer-awaits" onClick={goThere} data-testid="answer-awaits">
      <IconHandClick size={16} stroke={1.8} className="shrink-0" aria-hidden="true" />
      <span className="min-w-0 flex-1">{t("awaits", { count: awaited })}</span>
      <span className="answer-awaits-go">
        {t("goThere")}
        <IconArrowDown size={14} stroke={2} aria-hidden="true" />
      </span>
    </UnstyledButton>
  );
  const steps = hasSteps && (
    <div id={stepsId} hidden={!stepsOpen} className="answer-steps">
      {/* Measured when it shows: a hidden row has no width. */}
      {stepsOpen && <RunSteps stages={stages} onOpen={onDetails} />}
    </div>
  );
  const scrolls = ends.above || ends.below;
  const body = (
    <>
      <div
        ref={held}
        role="group"
        aria-label={t("text")}
        aria-live="polite"
        aria-busy={!done}
        // Scrolls when it is long: with the keyboard too.
        tabIndex={scrolls ? 0 : undefined}
        data-scrolls={scrolls || undefined}
        className="run-answer"
      >
        <div ref={sheet} className="answer-sheet">
          {full && (
            <>
              <Asked
                runId={runId}
                question={question}
                busy={!done && !reading}
                handedBy={handedBy}
                again={again}
              />
              {sent}
            </>
          )}
          {reading && <Waiting />}
          {children}
          {done && !answered && <p className="m-0 text-sm text-muted">{t("none")}</p>}
        </div>
      </div>
      {scrolls && (
        <div className="answer-ends">
          {ends.above && (
            <Tooltip label={t("toTop")}>
              <ActionIcon
                variant="default"
                size={30}
                radius="xl"
                aria-label={t("toTop")}
                onClick={() => goTo("top")}
              >
                <IconChevronsUp size={16} stroke={1.8} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          )}
          {ends.below && (
            <Tooltip label={t("toEnd")}>
              <ActionIcon
                variant="default"
                size={30}
                radius="xl"
                aria-label={t("toEnd")}
                onClick={() => goTo("bottom")}
              >
                <IconChevronsDown size={16} stroke={1.8} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          )}
        </div>
      )}
    </>
  );

  if (full)
    return (
      <Modal
        opened
        onClose={() => onFull(false)}
        fullScreen
        withCloseButton={false}
        closeOnEscape={!formOpen}
        // From one answer to the next, the window stays.
        transitionProps={arrivedBy ? { duration: 0 } : undefined}
        aria-label={t("title")}
        className="answer-full"
      >
        <div
          className="answer-page"
          data-testid="answer-full"
          // Reading starts at the top, with no button marked before anyone used the keyboard.
          tabIndex={-1}
          data-autofocus={arrivedBy ? undefined : true}
        >
          <div className="answer-head">
            <div className="min-w-0 flex-1">
              {topic && several ? (
                <TopicNav topic={topic} runId={runId} onOpen={travel} sides={sides} arrivedBy={arrivedBy} />
              ) : (
                <span className="text-xs font-medium text-muted">{t("title")}</span>
              )}
            </div>
            {actions}
            {below}
          </div>
          {steps}
          {!done && !answered && !reading && <RunSteps stages={stages} onOpen={onDetails} />}
          {!reading && work}
          {body}
          {foot && <div className="answer-foot">{foot}</div>}
          <GoalLine runId={runId} done={done} />
        </div>
        {topic &&
          sides &&
          (["previous", "next"] as const).map((way) => (
            <div key={way} className="answer-side" data-way={way}>
              <TopicStep
                topic={topic}
                runId={runId}
                way={way}
                onOpen={travel}
                size={44}
                autoFocus={arrivedBy === way}
              />
            </div>
          ))}
      </Modal>
    );
  return (
    <section
      aria-label={t("title")}
      className="answer-card"
      data-thing={t("title")}
      data-testid="answer-card"
    >
      <div className="answer-head">
        <span className="answer-name min-w-0 flex-1 text-xs font-medium text-muted">{t("title")}</span>
        {actions}
        {below}
      </div>
      {steps}
      {body}
      {foot && <div className="answer-foot">{foot}</div>}
      <GoalLine runId={runId} done={done} />
    </section>
  );
}
