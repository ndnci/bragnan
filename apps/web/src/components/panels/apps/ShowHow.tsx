"use client";

import { Button, Switch, Textarea, TextInput, UnstyledButton } from "@mantine/core";
import { IconPlayerStop, IconScreenShare, IconX } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { useOffered } from "@/lib/access";
import { transcribeAudio, useVoiceSettings } from "@/lib/api";
import { clock, sheets, told, watchWork, type Moment, type Watching } from "@/lib/demonstration";
import { MicrophoneError } from "@/lib/microphone";
import { canShow, openSight } from "@/lib/sight";
import { useUi } from "@/lib/store";
import { DisabledReason, GuideLink, InfoBadge, SubmitButton } from "../../Explain";
import { Notice } from "../../Notice";
import { FormActions, FormModal } from "../../FormModal";

type Step =
  | { at: "before" }
  | { at: "watching"; seconds: number; moments: number }
  | { at: "writing" }
  | { at: "after"; moments: Moment[]; lost: number };

/**
 * Teaching a way of working by doing it (ADR-0215): the person shows their screen and says what they do, takes out
 * what they do not want to give, and sends it as an ordinary message that asks for a skill.
 */
export function ShowHow() {
  const t = useTranslations("skills.show");
  const offered = useOffered("demonstrations");
  const [opened, setOpened] = useState(false);
  if (!offered) return null;
  const why = canShow("screen") ? null : t("noScreen");
  return (
    <>
      <DisabledReason reason={why}>
        <Button
          variant="default"
          size="compact-sm"
          disabled={!!why}
          leftSection={<IconScreenShare size={14} aria-hidden="true" />}
          onClick={() => setOpened(true)}
        >
          {t("open")}
        </Button>
      </DisabledReason>
      {opened && <Demonstration onClose={() => setOpened(false)} />}
    </>
  );
}

function Demonstration({ onClose }: { onClose: () => void }) {
  const t = useTranslations("skills.show");
  const tf = useTranslations("features");
  const tm = useTranslations("composer.micError");
  const tc = useTranslations("common");
  const locale = useLocale();
  const mode = useVoiceSettings().data?.mode;
  const draftRequest = useUi((s) => s.draftRequest);
  const [title, setTitle] = useState("");
  const [voice, setVoice] = useState(true);
  const [step, setStep] = useState<Step>({ at: "before" });
  const [said, setSaid] = useState("");
  const [varies, setVaries] = useState("");
  const [failed, setFailed] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  const watching = useRef<Watching | null>(null);
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
      watching.current?.drop();
      watching.current = null;
    };
  }, []);

  // The browser's own voice writes down what it hears only while its page is in front.
  const noVoice = mode === undefined || mode === "system" ? t("noVoice") : null;
  const heard = voice && !noVoice;

  const stop = async () => {
    const work = watching.current;
    // The browser's own bar and the button may both end it.
    if (!work) return;
    watching.current = null;
    setStep({ at: "writing" });
    const shown = await work.stop();
    if (!here.current) return;
    setSaid(told(shown.words));
    setStep({ at: "after", moments: shown.moments, lost: shown.lost });
  };

  const start = async () => {
    setFailed(null);
    setStarting(true);
    try {
      const screen = await openSight("screen");
      if (!screen) return;
      const work = await watchWork(screen, {
        onBeat: (seconds, moments) => {
          if (watching.current) setStep({ at: "watching", seconds, moments });
        },
        onOver: () => void stop(),
        write: heard ? (audio) => transcribeAudio(audio, locale) : undefined,
      });
      if (!here.current) return work.drop();
      watching.current = work;
      setStep({ at: "watching", seconds: 0, moments: 0 });
    } catch (e) {
      if (here.current) setFailed(e instanceof MicrophoneError ? tm(e.reason) : t("failed"));
    } finally {
      if (here.current) setStarting(false);
    }
  };

  const hand = async (moments: Moment[]) => {
    setFailed(null);
    setStarting(true);
    try {
      const files = await sheets(moments, (n) => t("fileName", { n }));
      if (!here.current) return;
      const parts = [
        t("request.begin", { title: title.trim(), count: moments.length }),
        said.trim() && `${t("request.said")}\n${said.trim()}`,
        varies.trim() && t("request.varies", { what: varies.trim() }),
        t("request.end"),
      ];
      onClose();
      draftRequest(parts.filter(Boolean).join("\n\n"), files);
    } catch {
      if (here.current) setFailed(t("noPictures"));
    } finally {
      if (here.current) setStarting(false);
    }
  };

  return (
    <FormModal
      opened
      onClose={onClose}
      guarded={step.at !== "before"}
      size={step.at === "after" ? "xl" : "lg"}
      title={
        <span className="flex flex-wrap items-center gap-2">
          {t("title")}
          <InfoBadge info={tf("experimentalInfo")} size="sm" variant="light" color="accent">
            {tf("experimental")}
          </InfoBadge>
        </span>
      }
    >
      <div className="flex flex-col gap-4" data-testid="demonstration">
        {step.at === "before" && (
          <form
            className="flex flex-col gap-4"
            onSubmit={(e) => {
              e.preventDefault();
              void start();
            }}
          >
            <p className="m-0 text-sm text-muted">{t("intro")}</p>
            <TextInput
              data-autofocus
              required
              label={t("what")}
              placeholder={t("whatExample")}
              maxLength={120}
              value={title}
              onChange={(e) => setTitle(e.currentTarget.value)}
            />
            <DisabledReason reason={noVoice} className="self-start">
              <Switch
                label={t("voice")}
                description={t("voiceHint")}
                checked={heard}
                disabled={!!noVoice}
                onChange={(e) => setVoice(e.currentTarget.checked)}
              />
            </DisabledReason>
            <Notice tone="warn">{t("careful")}</Notice>
            <p className="m-0 text-xs text-muted">{t("needsSight")}</p>
            <GuideLink page="docs/guide/demonstrations" />
            {failed && <Notice role="alert">{failed}</Notice>}
            <FormActions onCancel={onClose}>
              <SubmitButton loading={starting} disabled={!title.trim()}>
                {t("start")}
              </SubmitButton>
            </FormActions>
          </form>
        )}

        {step.at === "watching" && (
          <>
            <p className="m-0 text-3xl font-semibold tabular-nums" role="timer">
              {clock(step.seconds)}
            </p>
            <p className="m-0 text-sm">{t("kept", { count: step.moments })}</p>
            <p className="m-0 text-sm text-muted">{t(heard ? "goOnSpeaking" : "goOn")}</p>
            <FormActions onCancel={onClose}>
              <Button
                color="red"
                leftSection={<IconPlayerStop size={16} aria-hidden="true" />}
                onClick={() => void stop()}
              >
                {t("stop")}
              </Button>
            </FormActions>
          </>
        )}

        {step.at === "writing" && (
          <p className="m-0 text-sm" role="status">
            {t("writing")}
          </p>
        )}

        {step.at === "after" && (
          <>
            <p className="m-0 text-sm text-muted">{t("review")}</p>
            {step.moments.length === 0 ? (
              <Notice tone="warn">{t("nothing")}</Notice>
            ) : (
              <ul
                className="m-0 grid list-none grid-cols-2 gap-3 p-0 sm:grid-cols-3"
                aria-label={t("pictures")}
              >
                {step.moments.map((m) => (
                  <Seen
                    key={m.at}
                    moment={m}
                    onRemove={() => setStep({ ...step, moments: step.moments.filter((o) => o !== m) })}
                  />
                ))}
              </ul>
            )}
            {step.lost > 0 && <Notice tone="warn">{t("lost", { count: step.lost })}</Notice>}
            <Textarea
              label={t("said")}
              description={t("saidHint")}
              autosize
              minRows={3}
              maxRows={10}
              value={said}
              onChange={(e) => setSaid(e.currentTarget.value)}
            />
            <Textarea
              label={t("varies")}
              description={t("variesHint")}
              autosize
              minRows={2}
              maxRows={6}
              value={varies}
              onChange={(e) => setVaries(e.currentTarget.value)}
            />
            <p className="m-0 text-xs text-muted">{t("next")}</p>
            {failed && <Notice role="alert">{failed}</Notice>}
            <div className="flex flex-wrap justify-end gap-2">
              <Button variant="default" onClick={onClose}>
                {tc("cancel")}
              </Button>
              <Button variant="default" onClick={() => setStep({ at: "before" })}>
                {t("again")}
              </Button>
              <Button
                loading={starting}
                // “No picture is left” is said above.
                data-reason-shown
                disabled={step.moments.length === 0}
                onClick={() => void hand(step.moments)}
              >
                {t("hand")}
              </Button>
            </div>
          </>
        )}
      </div>
    </FormModal>
  );
}

/** A picture of the demonstration, which can be taken out. */
function Seen({ moment, onRemove }: { moment: Moment; onRemove: () => void }) {
  const t = useTranslations("skills.show");
  const picture = useRef<HTMLImageElement>(null);
  useEffect(() => {
    const url = URL.createObjectURL(moment.picture);
    if (picture.current) picture.current.src = url;
    return () => URL.revokeObjectURL(url);
  }, [moment.picture]);
  const when = clock(moment.at);
  return (
    <li className="relative overflow-hidden rounded-xl border border-line bg-surface">
      {/* eslint-disable-next-line @next/next/no-img-element -- it only exists in this page */}
      <img ref={picture} alt={t("picture", { when })} className="block aspect-video w-full object-contain" />
      <span className="block px-2 py-1 text-xs tabular-nums text-muted">{when}</span>
      <UnstyledButton
        aria-label={t("remove", { when })}
        className="absolute end-1.5 top-1.5 grid size-7 place-items-center rounded-full bg-bg/90 text-ink shadow"
        onClick={onRemove}
      >
        <IconX size={15} aria-hidden="true" />
      </UnstyledButton>
    </li>
  );
}
