"use client";

import { Button } from "@mantine/core";
import { useSessionStorage } from "@mantine/hooks";
import { IconArrowUpRight, IconMessagePlus, IconMessageQuestion } from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "next-intl";
import { useCallback, useState } from "react";
import { stillThere } from "@bragnan/client/draft";
import { NO_OPTIONS } from "@bragnan/client/requestLimits";
import { Projection } from "@bragnan/presence/projection";
import { can } from "@/lib/access";
import { useAccepting } from "@/lib/accepting";
import { useHurrying } from "@/lib/hurrying";
import { requestQuery, useAgentReady, useCancelRun, useMe, useSteerRun } from "@/lib/api";
import { useTopic } from "@/lib/board";
import { useLaunchAgain } from "@/lib/launchAgain";
import { useCanEdit } from "@/lib/versions";
import { useUi, type ShownRequest } from "@/lib/store";
import { useUsual } from "@/lib/usual";
import { useSaysFailure, useSend } from "@/lib/useSend";
import { Composer } from "../Composer";
import { Explained } from "../Explain";
import { useNotify } from "../panels/ui";
import { RunResult } from "../RunResult";
import type { Ask } from "../answer/context";
import { Thread } from "../thread/Thread";

const nothing = () => undefined;

/**
 * Asks Bragnan something and reads the answer without leaving the page: the same message box as on the home screen,
 * the same answer, which opens there when it needs room. What is on screen here is kept for this window alone.
 */
export function AskTile({ id }: { id: string }) {
  const t = useTranslations("pages.ask");
  const tr = useTranslations("run");
  const tc = useTranslations("composer");
  const tips = useTranslations("tips.pages");
  const locale = useLocale();
  const qc = useQueryClient();
  const role = useMe().data?.role;
  const agent = useAgentReady();
  const notify = useNotify();
  const fail = useSaysFailure();
  const cancel = useCancelRun();
  const steer = useSteerRun();
  const { launch, launching } = useLaunchAgain();
  const canEdit = useCanEdit();
  const openRequest = useUi((s) => s.openRequest);
  const awaits = useUi((s) => s.awaits);
  const [run, setRun] = useSessionStorage<ShownRequest | null>({
    key: `bragnan.ask.${id}`,
    defaultValue: null,
    getInitialValueInEffect: false,
  });
  // Read aloud, and followed from its start, only when it was sent from here and now.
  const [fresh, setFresh] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const [tries, setTries] = useState(0);
  // No sphere here, and no picture of what it does: the steps say it in less room.
  const [projection] = useState(() => new Projection(null));
  // What it asks, and what went wrong, is between the answer and the box: nobody has to scroll to find it.
  const [under, setUnder] = useState<HTMLDivElement | null>(null);
  const onPhase = useCallback((terminal: boolean) => setRunning(!terminal), []);
  const { data: topic, dataUpdatedAt: topicReadAt } = useTopic(run?.id);
  const { send, uploading, sending } = useSend({
    run,
    onSent: (request) => {
      // Nothing of a private conversation stays, not even its question.
      if (request.private) return openRequest(request);
      setRun(request);
      setFresh(request.id);
      setRunning(true);
    },
  });

  /** One that failed or was stopped goes on; one that was answered is answered from the beginning, with its files. */
  const again = async (anew: boolean) => {
    if (!run) return;
    if (!anew || canEdit) {
      const now = await launch(run.id, anew);
      if (!now) return;
      if (now.same) setTries((n) => n + 1);
      else {
        setRun(now.request);
        setFresh(now.request.id);
      }
      setRunning(true);
      return;
    }
    try {
      const whole = await qc.fetchQuery(requestQuery(run.id));
      const files = stillThere(whole.files);
      const kept = { ids: files.map((f) => f.id), names: files.map((f) => f.name) };
      await send(whole.question ?? run.question, [], false, NO_OPTIONS, kept);
    } catch (e) {
      fail(e);
    }
  };

  // As one they write: with what they usually give.
  const [usual] = useUsual();
  const ask: Ask = (text, given) => void send(text, [], false, { ...usual, ...given });
  const accepting = useAccepting(run);
  const hurrying = useHurrying(run?.id ?? null, running);
  const allowed = can(role, "ask");
  const lends = can(role, "models");
  // Who may connect no model at all is told to ask for one.
  const connects = allowed && (lends || can(role, "own_models"));
  return (
    <div className="page-ask" data-asked={run !== null || undefined}>
      {run && (
        <>
          <div className="flex shrink-0 flex-wrap justify-end gap-1">
            <Explained info={tips("askNew")}>
              <Button
                size="compact-xs"
                variant="subtle"
                leftSection={<IconMessagePlus size={14} aria-hidden="true" />}
                onClick={() => {
                  setRun(null);
                  setRunning(false);
                }}
              >
                {t("new")}
              </Button>
            </Explained>
            <Explained info={tips("askOpen")}>
              <Button
                size="compact-xs"
                variant="subtle"
                rightSection={<IconArrowUpRight size={14} aria-hidden="true" />}
                onClick={() => openRequest({ ...run, fresh: false })}
              >
                {t("open")}
              </Button>
            </Explained>
          </div>
          <Thread
            run={{ ...run, fresh: fresh === run.id }}
            topic={topic}
            topicReadAt={topicReadAt}
            onOpen={(r, how) => {
              const request = { id: r.run_id, question: r.question, conversationId: r.conversation_id };
              if (how === "show") return setRun(request);
              openRequest(request, how === "answer");
              if (how === "details") useUi.getState().showDetails(true);
            }}
            onAsk={ask}
            asking={sending}
          >
            <RunResult
              key={`${run.id}:${tries}`}
              thread
              low
              bare
              aside={false}
              runId={run.id}
              question={run.question}
              files={run.files}
              speak={fresh === run.id}
              beside={null}
              under={under}
              overhead={null}
              projection={projection}
              discreet={false}
              onPhase={onPhase}
              onReading={nothing}
              onAsk={ask}
              onRetry={(anew) => void again(anew)}
              asking={sending || launching}
              onTopicRequest={(r, full) =>
                openRequest({ id: r.run_id, question: r.question, conversationId: r.conversation_id }, full)
              }
            />
          </Thread>
          <div ref={setUnder} className="page-ask-under" />
        </>
      )}
      {!run && (
        <p className="m-0 flex min-h-0 flex-1 flex-col items-center justify-center gap-2 overflow-hidden text-center text-[13px] text-muted">
          <IconMessageQuestion size={30} stroke={1.4} className="text-accent" aria-hidden="true" />
          {t("empty")}
        </p>
      )}
      <Composer
        within
        locale={locale}
        attachments
        uploading={uploading}
        canSend={allowed && (agent.ready || agent.loading)}
        onUnavailable={connects ? () => useUi.getState().connectModel(lends) : undefined}
        unavailable={allowed ? undefined : tc("roleOff")}
        onTopic={run !== null}
        accepting={accepting}
        hurrying={hurrying}
        busy={(run !== null && running) || sending || uploading !== null}
        awaited={run !== null && awaits === run.id}
        onSend={(text, files, newTopic, options, edits) =>
          send(text, files, newTopic, options, edits ? { ids: [], names: [], edits } : undefined)
        }
        onStop={() => run && cancel.mutate(run.id, { onError: fail })}
        stopping={running && run !== null && cancel.variables === run.id && !cancel.isError}
        onSteer={(text) =>
          run &&
          steer.mutate(
            { id: run.id, text },
            {
              onSuccess: () => notify.saved(tr(awaits === run.id ? "saidInstead" : "steered")),
              onError: fail,
            },
          )
        }
      />
    </div>
  );
}
