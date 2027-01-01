"use client";

import type { Ask } from "./answer/context";
import { canBeApp } from "@bragnan/client/answerApp";
import { useMediaQuery } from "@mantine/hooks";
import { useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "next-intl";
import dynamic from "next/dynamic";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { shownLines } from "@bragnan/client/work";
import type { Schemas } from "@bragnan/sdk";
import { createPortal } from "react-dom";
import { isCut, useVoiceSettings, useWholeQuestion } from "@/lib/api";
import { useSeen } from "@/lib/board";
import { useGuide } from "@/lib/guide";
import { stagesOf } from "@/lib/runSteps";
import { isTerminal, useRunStream } from "@/lib/runStream";
import { speaker } from "@/lib/speaker";
import { useUi } from "@/lib/store";
import { speechText } from "@/lib/voice";
import { useNotify } from "./panels/ui";
import { Attached } from "./run/Attached";
import { AtLimit, Reports, WentOn } from "./run/RequestLimits";
import { RunSpeech } from "./run/RunSpeech";
import { RunSteps } from "./run/RunSteps";
import { TopicNote } from "./run/TopicNote";
import { Checked } from "./run/Checked";
import { WorkLog } from "./run/WorkLog";
import { AnswerBody, isAnswered } from "./answer/AnswerBody";
import { Dislike } from "./answer/Dislike";
import { Asked } from "./thread/Asked";
import { FirstNote } from "./thread/FirstNote";
import { MessageVersions } from "./thread/MessageVersions";
import { useCanEdit, useEditMessage, useIsEdited } from "@/lib/versions";
import { HandedBy } from "./thread/HandedBy";
import { Marks } from "./thread/Marks";
import { MessageTools, useMessageMenu, type Again } from "./thread/MessageMenu";
import { useCut } from "./thread/WholeMessage";
import { Waiting } from "./thread/PastExchange";
import { AnswerCard } from "./answer/AnswerCard";
import { TopicNav } from "./requests/TopicNav";
import { MakeApp } from "./answer/MakeApp";
import { HelperCorona, HelperCount } from "./helpers/HelperCorona";
import { Hologram } from "./hologram/Hologram";
import type { Projection } from "@bragnan/presence/projection";

const SeenScreen = dynamic(() => import("./SeenScreen").then((m) => m.SeenScreen));
const LiveBrowser = dynamic(() => import("./LiveBrowser").then((m) => m.LiveBrowser));
const CompareWindow = dynamic(() => import("./compare/CompareWindow").then((m) => m.CompareWindow));
const HelpersWindow = dynamic(() => import("./helpers/HelpersWindow").then((m) => m.HelpersWindow));
const RunDetails = dynamic(() => import("./run/RunDetails").then((m) => m.RunDetails));

/** An answer longer than this needs the room of what was done on the way. A sentence said between two actions is shorter. */
const LONG = 280;

/**
 * The request on screen (ADR-0082): the steps it goes through, what the sphere says of it, then
 * the answer as it streams, in its card (ADR-0092), which takes the steps in once it is over.
 * Markdown, never HTML. Everything else is in its details.
 */
export function RunResult({
  runId,
  question,
  files,
  onPhase,
  onReading,
  aside,
  speak = false,
  beside,
  overhead,
  projection,
  discreet,
  onAsk,
  onRetry,
  asking,
  topic,
  onTopicRequest,
  thread = false,
  under,
  low = false,
  flat = false,
  bare = false,
}: {
  runId: string;
  question: string;
  /** Names of the files sent with it from here; unknown for a request opened later. */
  files?: string[];
  onPhase: (terminal: boolean) => void;
  /** There is an answer to read, or no longer. */
  onReading: (reading: boolean) => void;
  /** On a phone, the sphere is a small one in the line of the header. */
  aside: boolean;
  /** Read the answer aloud when the voice settings say so (VO-001). */
  speak?: boolean;
  /** Where the sphere speaks from, beside it. */
  beside: HTMLElement | null;
  /** Where what it projects goes, above it, and the light itself. */
  overhead: HTMLElement | null;
  projection: Projection;
  /** A private request. */
  discreet: boolean;
  /** Sends the next message of this conversation. */
  onAsk: Ask;
  /** Tries again: the same request taken up again if it failed, else the same thing asked again. */
  /** Launches the request again: from the beginning, or from where it failed or was stopped. */
  onRetry: (anew: boolean) => void;
  /** A message is being sent. */
  asking: boolean;
  /** Its topic, and the way to the others. */
  topic?: Schemas["TopicRequests"];
  onTopicRequest: (request: Schemas["TopicRequests"]["requests"][number], full: boolean) => void;
  /** It is one of the exchanges of a thread (thread/Thread.tsx), which scrolls around all of them. */
  thread?: boolean;
  /** Where what is said of it goes when that is not beside the sphere; without it, in the page. */
  under?: HTMLElement | null;
  /** Not beside the sphere, whatever the width of the screen: there is none, or not the room. */
  low?: boolean;
  /** What it is doing is shown as a still picture in the page: no sphere projects it. */
  flat?: boolean;
  /** There is no sphere beside what is said of it. */
  bare?: boolean;
}) {
  const t = useTranslations("run");
  const tm = useTranslations("message");
  const notify = useNotify();
  const view = useRunStream(runId, { fresh: speak });
  const qc = useQueryClient();
  const done = isTerminal(view.phase);
  const { press, ...menu } = useMessageMenu();
  const edit = useEditMessage(runId);
  const edited = useIsEdited(runId);
  const [folded, words] = useCut();
  const { phase, reading, steps, plan, approvals, text, check } = view;
  const stages = useMemo(
    () => stagesOf({ phase, steps, plan, approvals, text, check }),
    [phase, steps, plan, approvals, text, check],
  );

  useEffect(() => onPhase(done || reading), [done, reading, onPhase]);
  useSeen(runId, done);

  // The answer read aloud when it completes on screen (not one already done when shown, and not
  // later when the settings change); in a conversation, listening follows.
  const voice = useVoiceSettings(speak);
  const locale = useLocale();
  const requestListen = useUi((s) => s.requestListen);
  const sawRunning = useRef(false);
  const decided = useRef(false);
  /** It was asked by voice, after the phrase that wakes Bragnan. */
  const [aloud] = useState(() => !!speak && useUi.getState().readNext);
  useEffect(() => {
    if (aloud) useUi.getState().setReadNext(false);
  }, [aloud]);
  const left = useRef(false);
  const failed = useRef(notify.error);
  useEffect(() => {
    failed.current = notify.error;
  });
  useEffect(() => {
    if (!done && !reading) sawRunning.current = true;
  }, [done, reading]);
  useEffect(() => {
    const s = voice.data;
    if (!speak || decided.current || !done || !s) return;
    decided.current = true;
    if (!sawRunning.current || phase !== "succeeded" || !text || !(s.speak_replies || aloud)) return;
    void speechText(text, t("codeOmitted")).then((words) => {
      if (left.current) return;
      void speaker.speak(words, {
        mode: s.speak_mode ?? s.mode,
        lang: locale,
        rate: s.rate,
        voice: s.voice,
        onEnd: () => {
          if (s.conversation) requestListen();
        },
        onError: (e) => failed.current(e),
      });
    });
  }, [speak, aloud, done, phase, text, voice.data, locale, requestListen, t]);
  // What the agent shows opens once, when its answer just finished on this screen; reading an old
  // answer again, or reconnecting, only offers the button.
  const startGuide = useGuide((s) => s.start);
  const guided = useRef(false);
  const guide = view.guide;
  useEffect(() => {
    if (!speak || guided.current || !done || !guide) return;
    guided.current = true;
    if (sawRunning.current && phase === "succeeded") startGuide(guide.steps);
  }, [speak, done, guide, phase, startGuide]);
  // A new request or leaving the answer stops the reading.
  useEffect(() => {
    left.current = false;
    return () => {
      left.current = true;
      speaker.stop();
    };
  }, []);
  // Tools may have changed what the profile shows (the agent's name, permissions...): once it ended on this
  // screen, not when an old one is opened.
  useEffect(() => {
    if (done && sawRunning.current) void qc.invalidateQueries();
  }, [done, qc]);

  // The live view of the run's browser, when it used one (BR-002).
  const [live, setLive] = useState(false);
  // What it asked the person to do there, wherever they open it from, until they say it is done.
  const handedOver = view.approvals.find((a) => a.tool === "browser_handover" && a.status === "pending");
  // What it saw of the person's own screen (ADR-0147).
  const [seen, setSeen] = useState(false);
  const details = useUi((s) => s.route.panel === null && s.route.request === runId && !!s.route.details);
  const showDetails = useUi((s) => s.showDetails);
  const full = useUi((s) => s.route.panel === null && s.route.request === runId && !!s.route.answer);
  const showAnswer = useUi((s) => s.showAnswer);
  // Beside the sphere there is room on a wide screen; on a narrow one it is in the page, under it.
  const narrow = useMediaQuery("(max-width: 899px)", false, { getInitialValueInEffect: false }) || low;
  const quiet = useUi((s) => s.menuOpen || s.onboardingOpen);
  const comparing = useUi((s) => s.route.panel === null && s.route.request === runId && !!s.route.compare);
  // Its helpers, around the sphere and in their window (ADR-0123).
  const helpers = useUi((s) =>
    s.route.panel === null && s.route.request === runId ? s.route.helpers : undefined,
  );
  const helped = steps.some((s) => s.tool === "delegate");
  const again = () => onRetry(phase === "succeeded");
  const canEdit = useCanEdit();
  const relaunch: Again | undefined =
    done && !reading
      ? { goesOn: phase !== "succeeded", anew: canEdit && !view.handedBy, launch: onRetry }
      : undefined;
  const speech = !quiet && !reading && (
    <RunSpeech
      view={view}
      stages={stages}
      runId={runId}
      inline={narrow}
      aside={aside}
      bare={bare}
      onLive={() => setLive(true)}
      onScreen={() => setSeen(true)}
      onRetry={again}
      asking={asking}
    />
  );
  const canMakeApp = useMemo(() => done && canBeApp(text), [done, text]);
  const [making, setMaking] = useState(false);
  const answered = isAnswered(view);
  // What it does on the way is read as its answer is: on a phone, the sphere makes room for it.
  const toRead = answered || (!done && shownLines(view.work, steps).length > 0);
  useLayoutEffect(() => {
    onReading(toRead);
    return () => onReading(false);
  }, [toRead, onReading]);
  const projected = !quiet && !reading && (
    <Hologram
      view={view}
      runId={runId}
      projection={projection}
      discreet={discreet}
      flat={flat}
      onLive={() => setLive(true)}
    />
  );
  const ongoing = (
    <div className="run-route w-full shrink-0">
      <RunSteps stages={stages} onOpen={() => showDetails(true, runId)} />
    </div>
  );
  const whole = useWholeQuestion(runId, question, full || thread || details);
  const cut = folded || isCut(question);
  const asked = (
    <span ref={words} className="line-clamp-2" dir="auto">
      {question}
    </span>
  );

  return (
    <>
      {narrow && under === undefined
        ? speech
        : speech && createPortalIn(narrow ? (under ?? null) : beside, speech)}
      {helped &&
        !quiet &&
        !aside &&
        !low &&
        beside &&
        createPortal(<HelperCorona runId={runId} busy={!done} />, beside)}
      {overhead && !flat && !aside && projected && createPortal(projected, overhead)}
      <section
        aria-label={t("request")}
        className={
          thread
            ? "thread-exchange"
            : "run-page mt-4 flex min-h-0 w-[min(var(--column,680px),100%)] flex-col items-center gap-3 text-start"
        }
      >
        {topic && !thread && (
          <TopicNav topic={topic} runId={runId} onOpen={(r) => onTopicRequest(r, false)} />
        )}
        {(aside || low) && helped && <HelperCount runId={runId} busy={!done} />}
        {thread ? (
          <Asked
            runId={runId}
            question={whole}
            busy={!done && !reading}
            handedBy={view.handedBy}
            again={relaunch}
          />
        ) : (
          <>
            <HandedBy by={view.handedBy} />
            <Marks runId={runId} />
            <p
              className="run-question m-0 max-w-[560px] shrink-0 text-center text-xs text-muted [overflow-wrap:anywhere]"
              data-held
              data-wordless={question.trim() === "" || undefined}
              data-edited={edited || undefined}
              {...press}
            >
              {question.trim() !== "" && (
                <span className="sr-only">{t(view.handedBy ? "agent" : "you")}: </span>
              )}
              {/* Its own first letter says its direction, not the word before it. */}
              {cut ? (
                <button
                  type="button"
                  data-words
                  title={tm("whole")}
                  className="block w-full cursor-pointer border-0 bg-transparent p-0 text-inherit [font:inherit] [text-align:inherit]"
                  onClick={() => menu.showWhole(true)}
                >
                  {asked}
                </button>
              ) : (
                asked
              )}
              <MessageTools
                runId={runId}
                question={question}
                busy={!done && !reading}
                cut={cut}
                menu={menu}
                onEdit={view.handedBy ? undefined : edit}
                again={relaunch}
              />
            </p>
          </>
        )}
        {!thread && <MessageVersions runId={runId} />}
        <Attached runId={runId} names={files} />
        {!thread && !done && !reading && !view.handedBy && <FirstNote runId={runId} />}
        {aside && view.context && (
          <div className="speech-low">
            <TopicNote key={`${runId}-${view.context.id}`} filed={view.context} runId={runId} />
          </div>
        )}
        {flat && projected}
        {reading && !full && <Waiting />}
        {!reading && !(done && answered) && ongoing}
        {!reading && !full && (
          <>
            {/* On a phone and in a thread, what is written is what is read. */}
            <WorkLog view={view} folded={text.length > LONG && (thread || aside)} />
            <Checked check={check} done={done} />
          </>
        )}
        {!thread && <AtLimit runId={runId} view={view} />}
        <WentOn view={view} />
        <Reports view={view} />
        {(answered || full) && (
          <AnswerCard
            runId={runId}
            stages={stages}
            work={
              <>
                <WorkLog view={view} />
                <Checked check={check} done={done} />
              </>
            }
            foot={
              phase === "succeeded" && answered && <Dislike question={whole} onAsk={onAsk} asking={asking} />
            }
            again={relaunch}
            asking={asking}
            done={done}
            reading={reading}
            writing={view.writing}
            full={full}
            onFull={(open) => showAnswer(open, runId)}
            onDetails={() => showDetails(true, runId)}
            onApp={canMakeApp ? () => setMaking(true) : undefined}
            question={whole}
            handedBy={view.handedBy}
            answered={answered}
            text={text}
            topic={topic}
            onTopicRequest={onTopicRequest}
            sent={<Attached runId={runId} names={files} />}
          >
            <AnswerBody runId={runId} view={view} done={done} onAsk={onAsk} onRetry={again} asking={asking} />
          </AnswerCard>
        )}
        {/* A thread is read from its end: the ways on come after what was written. */}
        {thread && <AtLimit runId={runId} view={view} />}
      </section>
      {making && <MakeApp runId={runId} onClose={() => setMaking(false)} />}
      {live && (
        <LiveBrowser runId={runId} opened onClose={() => setLive(false)} reason={handedOver?.summary} />
      )}
      {seen && <SeenScreen runId={runId} opened onClose={() => setSeen(false)} />}
      {helpers && <HelpersWindow runId={runId} helper={helpers === true ? null : helpers} busy={!done} />}
      {comparing && <CompareWindow runId={runId} question={question} />}
      {details && (
        <RunDetails
          opened
          onClose={() => showDetails(false)}
          runId={runId}
          question={whole}
          files={files}
          view={view}
          onLive={() => setLive(true)}
          onScreen={() => setSeen(true)}
        />
      )}
    </>
  );
}

function createPortalIn(place: HTMLElement | null, what: ReactNode) {
  return place && createPortal(what, place);
}
