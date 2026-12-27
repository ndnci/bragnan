"use client";

import { Button, Modal, Progress, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconCheck, IconMicrophone } from "@tabler/icons-react";
import {
  advance,
  LEARN_TIMES,
  OTHER_MS,
  PHRASE_LETTERS,
  phraseProblem,
  START,
  TRY_TIMES,
  USUAL_PHRASE,
  type Heard,
  type Sensitivity,
  type Setup,
} from "@bragnan/wake";
import engine from "@bragnan/wake/engine.json";
import { useTranslations } from "next-intl";
import { useCallback, useEffect, useRef, useState } from "react";
import { useMe, useSetWakePhrase } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { MicrophoneError } from "@/lib/microphone";
import { choose, useWake, type WakeTrouble } from "@/lib/wake";
import { openEar, type Ear } from "@/lib/wakeEar";

/**
 * Choosing the phrase that wakes Bragnan, by saying it: three times to learn it, three times in a row to
 * prove it, then something else for a while. It cannot be skipped: a phrase that nobody tried is one that
 * is not heard, or that anything wakes.
 */
export function WakeSetup({
  current,
  onClose,
}: {
  current: { phrase: string; sensitivity: Sensitivity } | null;
  onClose: () => void;
}) {
  const t = useTranslations("wake");
  const tc = useTranslations();
  const user = useMe().data?.user.id;
  const save = useSetWakePhrase();
  const hold = useWake((s) => s.set);
  const [phrase, setPhrase] = useState(current?.phrase ?? USUAL_PHRASE);
  const [asked, setAsked] = useState(false);
  const [setup, setSetup] = useState<Setup | null>(null);
  const [talking, setTalking] = useState(false);
  const [trouble, setTrouble] = useState<WakeTrouble | null>(null);
  const [left, setLeft] = useState(1);
  const ear = useRef<Ear | null>(null);
  const opening = useRef(0);
  const problem = phraseProblem(phrase);
  const sensitivity = current?.sensitivity ?? "normal";
  const step = setup?.step;
  const lines = setup?.lines;

  const close = useCallback(() => {
    opening.current++;
    ear.current?.close();
    ear.current = null;
  }, []);
  // This window has the microphone while it is open.
  useEffect(() => {
    hold({ choosing: true });
    return () => {
      hold({ choosing: false });
      close();
    };
  }, [hold, close]);

  const stop = () => {
    close();
    setTalking(false);
  };

  const heard = useCallback((what: Heard) => setSetup((s) => s && advance(s, what)), []);

  const start = async () => {
    setAsked(true);
    if (problem) return;
    stop();
    setTrouble(null);
    setSetup(null);
    const id = opening.current;
    const failed = (why: WakeTrouble) => {
      if (id !== opening.current) return;
      stop();
      setSetup(null);
      setTrouble(why);
    };
    try {
      const opened = await openEar(
        (news) => {
          if (id !== opening.current) return;
          if (news.kind === "ready") setSetup(START);
          else if (news.kind === "talking") setTalking(news.now);
          else if (news.kind === "failed") failed(news.old ? "unsupported" : "failed");
          else heard(news);
        },
        () => failed("unavailable"),
      );
      if (id === opening.current) ear.current = opened;
      else opened.close();
    } catch (e) {
      failed(e instanceof MicrophoneError ? e.reason : "failed");
    }
  };

  // What the engine looks for follows what was learned.
  useEffect(() => {
    if (!step || !lines) return;
    if (step === "done") return close();
    ear.current?.order(step === "learn" ? { kind: "learn" } : { kind: "try", lines, sensitivity });
  }, [step, lines, sensitivity, close]);

  // Something else is said for a while.
  const round = setup?.note === "silent";
  useEffect(() => {
    if (step !== "other") return;
    const began = performance.now();
    const timer = window.setInterval(() => {
      const rest = 1 - (performance.now() - began) / OTHER_MS;
      setLeft(Math.max(0, rest));
      if (rest > 0) return;
      window.clearInterval(timer);
      heard({ kind: "over" });
    }, 200);
    return () => window.clearInterval(timer);
  }, [step, round, heard]);

  const { mutate } = save;
  const keep = useCallback(() => {
    if (!lines || !user) return;
    mutate(
      { phrase: phrase.trim(), sounds: lines, model: engine.model.id, sensitivity },
      { onSuccess: () => choose(user, true) },
    );
  }, [lines, user, mutate, phrase, sensitivity]);
  const kept = useRef(false);
  useEffect(() => {
    if (step !== "done" || kept.current) return;
    kept.current = true;
    keep();
  }, [step, keep]);

  const said = phrase.trim();
  const times = step === "learn" ? LEARN_TIMES : TRY_TIMES;
  return (
    <Modal opened onClose={onClose} title={t("setup.title")} centered radius="lg" size="md">
      <div className="flex flex-col gap-4">
        {!setup && (
          <>
            <TextInput
              label={t("setup.phrase")}
              description={t("setup.phraseHint")}
              value={phrase}
              maxLength={PHRASE_LETTERS.max}
              onChange={(e) => setPhrase(e.currentTarget.value)}
              error={asked && problem ? t(`setup.problem.${problem}`) : undefined}
              data-autofocus
            />
            <p className="m-0 text-sm text-muted">{t("setup.plan")}</p>
            <p className="m-0 text-xs text-muted">{t("onDevice")}</p>
            {trouble && (
              <Alert color="red" role="alert">
                {t(`trouble.${trouble}`)}
              </Alert>
            )}
            <Button
              className="self-start"
              leftSection={<IconMicrophone size={17} stroke={1.6} aria-hidden="true" />}
              onClick={() => void start()}
            >
              {t("setup.start")}
            </Button>
          </>
        )}
        {setup && step !== "done" && (
          <>
            <p className="m-0 text-sm text-muted">{t(`setup.steps.${setup.step}`)}</p>
            {step === "other" ? (
              <>
                <blockquote className="m-0 border-0 border-s-2 border-solid border-line ps-3 text-base leading-relaxed">
                  {t("setup.other")}
                </blockquote>
                <Progress value={(1 - left) * 100} aria-label={t("setup.steps.other")} />
              </>
            ) : (
              <>
                <p className="m-0 text-center text-2xl font-medium" lang="">
                  {t("quoted", { phrase: said })}
                </p>
                <div
                  className="flex justify-center gap-2"
                  role="img"
                  aria-label={t("setup.count", { count: setup.count, times })}
                >
                  {Array.from({ length: times }, (_, i) => (
                    <span
                      key={i}
                      className={`grid h-7 w-7 place-items-center rounded-full border border-solid ${
                        i < setup.count
                          ? "border-accent bg-accent text-white"
                          : "border-line text-transparent"
                      }`}
                    >
                      <IconCheck size={15} stroke={2.4} aria-hidden="true" />
                    </span>
                  ))}
                </div>
              </>
            )}
            <p className="m-0 text-center text-xs text-muted" role="status" aria-live="polite">
              {t(talking ? "setup.hearing" : "setup.waiting")}
            </p>
            {setup.note && (
              <Alert color="yellow" role="status">
                {t(`setup.note.${setup.note}`)}
              </Alert>
            )}
            <div className="flex flex-wrap gap-2">
              <Button
                variant="default"
                onClick={() => {
                  stop();
                  setSetup(null);
                }}
              >
                {t("setup.change")}
              </Button>
            </div>
          </>
        )}
        {step === "done" && (
          <>
            <Alert
              color={save.isError ? "red" : "teal"}
              icon={save.isError ? undefined : <IconCheck size={18} aria-hidden="true" />}
              role="status"
            >
              {save.isError
                ? errorMessage(save.error, tc)
                : save.isSuccess
                  ? t("setup.done", { phrase: said })
                  : tc("common.loading")}
            </Alert>
            <Button className="self-start" loading={save.isPending} onClick={save.isError ? keep : onClose}>
              {save.isError ? tc("common.retry") : tc("common.close")}
            </Button>
          </>
        )}
      </div>
    </Modal>
  );
}
