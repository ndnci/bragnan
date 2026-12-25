"use client";

import { canBeApp } from "@bragnan/client/answerApp";
import { Button } from "@mantine/core";
import { useMediaQuery } from "@mantine/hooks";
import { useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "next-intl";
import dynamic from "next/dynamic";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { Schemas } from "@bragnan/sdk";
import { createPortal } from "react-dom";
import { useVoiceSettings, useWholeQuestion } from "@/lib/api";
import { useSeen } from "@/lib/board";
import { useGuide } from "@/lib/guide";
import { stagesOf } from "@/lib/runSteps";
import { isTerminal, useRunStream, withoutChoices, type RunStopped } from "@/lib/runStream";
import { speaker } from "@/lib/speaker";
import { useUi } from "@/lib/store";
import { speechText } from "@/lib/voice";
import { useNotify } from "./panels/ui";
import { ApiReview } from "./panels/ApisSettings";
import { ScriptReview } from "./panels/automations/Script";
import { Attached } from "./run/Attached";
import { Created } from "./run/Created";
import { PicturesNote } from "./run/ModelTrouble";
import { ProposalReview } from "./run/Proposal";
import { AtLimit, Reports } from "./run/RequestLimits";
import { RunSpeech } from "./run/RunSpeech";
import { RunSteps } from "./run/RunSteps";
import { SiteRefused } from "./run/SiteRefused";
import { TopicNote } from "./run/TopicNote";
import { AnswerCard } from "./answer/AnswerCard";
import { TopicNav } from "./requests/TopicNav";
import { AnswerValues } from "./answer/context";
import { MakeApp } from "./answer/MakeApp";
import { HelperCorona, HelperCount } from "./helpers/HelperCorona";
import { Hologram } from "./hologram/Hologram";
import type { Projection } from "@bragnan/presence/projection";
import { Markdown } from "./Markdown";

const SeenScreen = dynamic(() => import("./SeenScreen").then((m) => m.SeenScreen));
const LiveBrowser = dynamic(() => import("./LiveBrowser").then((m) => m.LiveBrowser));
const HelpersWindow = dynamic(() => import("./helpers/HelpersWindow").then((m) => m.HelpersWindow));
const RunDetails = dynamic(() => import("./run/RunDetails").then((m) => m.RunDetails));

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
  onAsk: (text: string) => void;
  /** Asks the same thing again, with the same files. */
  onRetry: () => void;
  /** A message is being sent. */
  asking: boolean;
  /** Its topic, and the way to the others. */
  topic?: Schemas["TopicRequests"];
  onTopicRequest: (request: Schemas["TopicRequests"]["requests"][number], full: boolean) => void;
}) {
  const t = useTranslations("run");
  const notify = useNotify();
  const view = useRunStream(runId);
  const qc = useQueryClient();
  const done = isTerminal(view.phase);
  const { phase, steps, plan, approvals, text } = view;
  const stages = useMemo(
    () => stagesOf({ phase, steps, plan, approvals, text }),
    [phase, steps, plan, approvals, text],
  );

  useEffect(() => onPhase(done), [done, onPhase]);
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
    if (!done) sawRunning.current = true;
  }, [done]);
  useEffect(() => {
    const s = voice.data;
    if (!speak || decided.current || !done || !s) return;
    decided.current = true;
    if (!sawRunning.current || phase !== "succeeded" || !text || !(s.speak_replies || aloud)) return;
    void speechText(text, t("codeOmitted")).then((words) => {
      if (left.current) return;
      void speaker.speak(words, {
        mode: s.mode,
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
  // Tools may have changed what the profile shows (the agent's name, permissions...).
  useEffect(() => {
    if (done) void qc.invalidateQueries();
  }, [done, qc]);

  // Automations whose program the assistant wrote in this request, once per automation.
  const scripts = [
    ...new Set(
      steps
        .filter(
          (s) =>
            s.status === "succeeded" &&
            s.subject?.kind === "automation" &&
            (s.tool === "create_automation_script" || s.tool === "update_automation_script"),
        )
        .map((s) => s.subject?.id ?? ""),
    ),
  ].filter(Boolean);
  // The APIs it proposed to connect, or to change (ADR-0089).
  const apis = new Map<string, boolean>();
  for (const s of steps) {
    if (s.status !== "succeeded" || s.subject?.kind !== "api" || !s.subject.id) continue;
    if (s.tool === "api_connect") apis.set(s.subject.id, true);
    else if (s.tool === "api_update" && !apis.has(s.subject.id)) apis.set(s.subject.id, false);
  }
  // The settings it proposed to change (ADR-0140).
  const proposals = [
    ...new Set(
      steps
        .filter((s) => s.status === "succeeded" && s.subject?.kind === "proposal")
        .map((s) => s.subject?.id ?? ""),
    ),
  ].filter(Boolean);

  // Sites that refused the server's address, one card each, three at most (ADR-0137).
  const refusedSites = [
    ...new Set(
      steps.flatMap((s) =>
        s.status === "failed" && s.subject?.kind === "refused_site" ? [s.subject.id] : [],
      ),
    ),
  ].slice(0, 3);
  // The live view of the run's browser, when it used one (BR-002).
  const [live, setLive] = useState<{ reason?: string } | null>(null);
  // What it saw of the person's own screen (ADR-0147).
  const [seen, setSeen] = useState(false);
  const details = useUi((s) => s.route.panel === null && s.route.request === runId && !!s.route.details);
  const showDetails = useUi((s) => s.showDetails);
  const full = useUi((s) => s.route.panel === null && s.route.request === runId && !!s.route.answer);
  const showAnswer = useUi((s) => s.showAnswer);
  // Beside the sphere there is room on a wide screen; on a narrow one it is in the page, under it.
  const narrow = useMediaQuery("(max-width: 899px)", false, { getInitialValueInEffect: false });
  const quiet = useUi((s) => s.menuOpen || s.onboardingOpen);
  // Its helpers, around the sphere and in their window (ADR-0123).
  const helpers = useUi((s) =>
    s.route.panel === null && s.route.request === runId ? s.route.helpers : undefined,
  );
  const helped = steps.some((s) => s.tool === "delegate");
  const speech = !quiet && (
    <RunSpeech
      view={view}
      stages={stages}
      runId={runId}
      inline={narrow}
      aside={aside}
      onLive={(reason) => setLive({ reason })}
      onScreen={() => setSeen(true)}
      onRetry={onRetry}
      asking={asking}
    />
  );
  const stopped = phase === "succeeded" ? view.stopped : null;
  const canMakeApp = useMemo(() => done && canBeApp(text), [done, text]);
  const [making, setMaking] = useState(false);
  const answered =
    text !== "" || scripts.length > 0 || apis.size > 0 || proposals.length > 0 || view.created.length > 0;
  useLayoutEffect(() => {
    onReading(answered);
    return () => onReading(false);
  }, [answered, onReading]);
  const whole = useWholeQuestion(runId, question, full);
  const shownText = withoutChoices(text, stopped?.choices ?? []);

  return (
    <>
      {narrow ? speech : beside && speech && createPortal(speech, beside)}
      {helped &&
        !quiet &&
        !aside &&
        beside &&
        createPortal(<HelperCorona runId={runId} busy={!done} />, beside)}
      {overhead &&
        !quiet &&
        !aside &&
        createPortal(
          <Hologram
            view={view}
            runId={runId}
            projection={projection}
            discreet={discreet}
            onLive={() => setLive({})}
          />,
          overhead,
        )}
      <section
        aria-label={t("request")}
        className="run-page mt-4 flex min-h-0 w-[min(680px,100%)] flex-col items-center gap-3 text-start"
      >
        {topic && <TopicNav topic={topic} runId={runId} onOpen={(r) => onTopicRequest(r, false)} />}
        {aside && helped && <HelperCount runId={runId} busy={!done} />}
        <p className="run-question m-0 max-w-[560px] shrink-0 text-center text-xs text-muted [overflow-wrap:anywhere]">
          <span className="sr-only">{t("you")}: </span>
          {/* Its own first letter says its direction, not the word before it. */}
          <span className="line-clamp-2" dir="auto">
            {question}
          </span>
        </p>
        <Attached runId={runId} names={files} />
        {aside && view.context && (
          <div className="speech-low">
            <TopicNote key={`${runId}-${view.context.id}`} filed={view.context} runId={runId} />
          </div>
        )}
        {!(done && answered) && (
          <div className="w-full shrink-0">
            <RunSteps stages={stages} onOpen={() => showDetails(true)} />
          </div>
        )}
        <AtLimit runId={runId} view={view} />
        <Reports view={view} />
        {(answered || full) && (
          <AnswerCard
            runId={runId}
            stages={stages}
            done={done}
            writing={view.writing}
            full={full}
            onFull={showAnswer}
            onDetails={() => showDetails(true)}
            onApp={canMakeApp ? () => setMaking(true) : undefined}
            question={whole}
            answered={answered}
            text={text}
            topic={topic}
            onTopicRequest={onTopicRequest}
            sent={<Attached runId={runId} names={files} />}
          >
            {text && (
              <div data-testid="agent-reply">
                <AnswerValues id={runId} ask={onAsk} asking={asking} written={done}>
                  <Markdown views writing={!done} source={shownText} className="answer-text" />
                </AnswerValues>
              </div>
            )}
            <Created media={view.created} />
            {/* A program the assistant wrote waits for the person's approval, under the reply that
                presents it (ADR-0066). */}
            {scripts.map((id) => (
              <ScriptReview key={id} automationId={id} inChat />
            ))}
            {[...apis].map(([id, proposed]) => (
              <ApiReview key={id} id={id} proposed={proposed} />
            ))}
            {proposals.map((id) => (
              <ProposalReview key={id} id={id} onAsk={onAsk} asking={asking} />
            ))}

            {view.unseen && (
              <PicturesNote unseen={view.unseen} onRetry={done ? onRetry : undefined} asking={asking} />
            )}
            {refusedSites.map((site) => (
              <SiteRefused key={site} site={site} onRetry={done ? onRetry : undefined} />
            ))}
            {stopped && <GoOn stopped={stopped} onAsk={onAsk} asking={asking} />}
          </AnswerCard>
        )}
      </section>
      {making && <MakeApp runId={runId} onClose={() => setMaking(false)} />}
      {live && <LiveBrowser runId={runId} opened onClose={() => setLive(null)} reason={live.reason} />}
      {seen && <SeenScreen runId={runId} opened onClose={() => setSeen(false)} />}
      {helpers && <HelpersWindow runId={runId} helper={helpers === true ? null : helpers} busy={!done} />}
      {details && (
        <RunDetails
          opened
          onClose={() => showDetails(false)}
          runId={runId}
          question={question}
          files={files}
          view={view}
          onLive={() => setLive({})}
          onScreen={() => setSeen(true)}
        />
      )}
    </>
  );
}

/** It stopped before its end: the answers it offers, or asking it to go on from there. */
function GoOn({
  stopped,
  onAsk,
  asking,
}: {
  stopped: RunStopped;
  onAsk: (text: string) => void;
  asking: boolean;
}) {
  const t = useTranslations("run");
  const [picked, setPicked] = useState<string | null>(null);
  const answers = stopped.choices.length > 0 ? stopped.choices : [t("goOn")];
  return (
    <div role="group" aria-label={t("goOnLabel")} className="flex flex-wrap gap-2" data-testid="run-go-on">
      {answers.map((a) => (
        <Button
          key={a}
          size="sm"
          radius="xl"
          variant="light"
          loading={asking && picked === a}
          className="h-auto max-w-full py-1.5"
          styles={{
            label: { whiteSpace: "normal", overflow: "visible", lineHeight: 1.35, textAlign: "start" },
          }}
          onClick={() => {
            if (asking) return;
            setPicked(a);
            onAsk(a);
          }}
        >
          <span dir="auto">{a}</span>
        </Button>
      ))}
    </div>
  );
}
