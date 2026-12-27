"use client";

import "./talk.css";
import { ActionIcon, Button, Loader, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconCamera,
  IconCameraOff,
  IconCameraRotate,
  IconExternalLink,
  IconMicrophone,
  IconMicrophoneOff,
  IconPhoneOff,
  IconScreenShare,
  IconScreenShareOff,
  IconSettings,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { unwrap } from "@bragnan/sdk";
import { useOffered } from "@/lib/access";
import { api, useMe, useTalk } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { MicrophoneError } from "@/lib/microphone";
import { canShow, openSight, SightError, watch, type Sight } from "@/lib/sight";
import { speaker } from "@/lib/speaker";
import { useUi } from "@/lib/store";
import {
  openTalk,
  told,
  type Talk,
  type TalkEnded,
  type TalkEvent,
  type TalkRequest,
  type TalkTurn,
} from "@/lib/talk";
import { InfoBadge } from "../Explain";
import { ListSkeleton } from "../panels/ui";
import { useHoldsEscape } from "../FormModal";
import { LargeWindow } from "../LargeWindow";

/** Bragnan is talked with as on the telephone (ADR-0203). Closing the window ends the talk. */
export default function TalkWindow() {
  const t = useTranslations("talk");
  const setOpen = useUi((s) => s.setTalkOpen);
  const close = () => setOpen(false);
  const me = useMe();
  const offered = useOffered("live_talk");
  useHoldsEscape(true, close);
  return (
    <LargeWindow
      opened
      onClose={close}
      closeOnEscape={false}
      size={760}
      title={
        <span className="flex flex-col gap-1.5">
          <span className="text-[19px] font-semibold leading-tight tracking-[-0.4px]">{t("title")}</span>
          <span className="block text-xs leading-snug text-muted">{t("about")}</span>
        </span>
      }
    >
      {offered ? <Ready /> : me.isSuccess && <Alert color="gray">{t("off")}</Alert>}
    </LargeWindow>
  );
}

/** What is missing to talk is said first, with the way to it. */
function Ready() {
  const t = useTranslations("talk");
  const talk = useTalk();
  const openSettings = useUi((s) => s.openSettings);
  if (!talk.data) return <ListSkeleton rows={2} />;
  if (talk.data.services.every((s) => s.masked))
    return (
      <Alert color="yellow" title={t("none")}>
        <div className="flex flex-col items-start gap-3">
          <span>{talk.data.services.length ? t("allMasked") : t("noneHow")}</span>
          <Button size="xs" variant="default" onClick={() => openSettings("models")}>
            {t("openModels")}
          </Button>
        </div>
      </Alert>
    );
  return <Held longest={talk.data.longest_minutes} />;
}

type Phase = "idle" | "opening" | "open";

function Held({ longest }: { longest: number }) {
  const t = useTranslations("talk");
  const tc = useTranslations();
  const format = useFormatter();
  const setPresence = useUi((s) => s.setPresence);
  const openSettings = useUi((s) => s.openSettings);
  const [phase, setPhase] = useState<Phase>("idle");
  /** The model listens: before, what is said is not heard. */
  const [listens, setListens] = useState(false);
  const [speaking, setSpeaking] = useState(false);
  const [muted, setMuted] = useState(false);
  const [turns, setTurns] = useState<TalkTurn[]>([]);
  const [cost, setCost] = useState<{ micros: number; currency: string } | null>(null);
  const [ended, setEnded] = useState<{ why: TalkEnded; detail?: string | null } | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const sights = useOffered("talk_sight");
  const talk = useRef<Talk | null>(null);
  /** Counts the talks: what an earlier one still tells is not heard. */
  const nth = useRef(0);
  const orb = useRef<HTMLDivElement>(null);
  const lines = useRef<HTMLDivElement>(null);

  const over = () => {
    nth.current += 1;
    talk.current?.close();
    talk.current = null;
    setPhase("idle");
    setListens(false);
    setSpeaking(false);
    setMuted(false);
    orb.current?.style.setProperty("--level", "0");
  };

  const start = () => {
    speaker.stop();
    const mine = ++nth.current;
    const heard =
      <A extends unknown[]>(what: (...a: A) => void) =>
      (...a: A) => {
        if (nth.current === mine) what(...a);
      };
    setPhase("opening");
    setTurns([]);
    setCost(null);
    setEnded(null);
    setFailed(null);
    const onEvent = (event: TalkEvent) => {
      if (event.type === "ready") setListens(true);
      else if (event.type === "cost") setCost(event);
      else if (event.type === "ended") {
        over();
        setEnded(event);
      } else setTurns((all) => told(all, event));
    };
    openTalk(async () => (await unwrap(api.POST("/api/v1/voice/talks"))).ticket, {
      onEvent: heard(onEvent),
      onLevel: heard((level) => orb.current?.style.setProperty("--level", String(Math.min(1, level * 6)))),
      onSpeaking: heard(setSpeaking),
      onLost: heard(() => {
        over();
        setFailed(t("lost"));
      }),
    }).then(
      (opened) => {
        // It was closed while the microphone was asked for.
        if (nth.current !== mine) return opened.close();
        talk.current = opened;
        setPhase("open");
      },
      heard((e: unknown) => {
        over();
        setFailed(e instanceof MicrophoneError ? tc(`composer.micError.${e.reason}`) : errorMessage(e, tc));
      }),
    );
  };

  // Closed: the microphone is let go, whatever the talk was doing.
  useEffect(
    () => () => {
      nth.current += 1;
      talk.current?.close();
      talk.current = null;
    },
    [],
  );
  // The sphere follows, and the phrase that wakes Bragnan is not listened for meanwhile.
  const state = phase === "idle" ? "idle" : speaking ? "speaking" : "listening";
  useEffect(() => {
    setPresence(state);
    return () => setPresence("idle");
  }, [state, setPresence]);
  useEffect(() => {
    lines.current?.scrollTo({ top: lines.current.scrollHeight });
  }, [turns]);

  const waits = turns.flatMap((turn) => turn.requests).filter((r) => r.state === "waits");
  const says =
    phase === "idle"
      ? t("idle")
      : !listens
        ? t("opening")
        : speaking
          ? t("speaking")
          : muted
            ? t("muted")
            : t("listening");
  return (
    <div className="talk" data-testid="talk">
      <div className="talk-stage">
        <div
          ref={orb}
          className="talk-orb"
          data-state={state}
          data-muted={muted || undefined}
          aria-hidden="true"
        >
          <span />
          <span />
          <span />
        </div>
        <p className="m-0 text-[15px] font-medium" role="status">
          {says}
        </p>
        <div className="flex items-center gap-3">
          {phase === "idle" ? (
            <Button
              size="md"
              radius="xl"
              leftSection={<IconMicrophone size={18} aria-hidden="true" />}
              onClick={start}
            >
              {turns.length || ended ? t("again") : t("start")}
            </Button>
          ) : (
            <>
              <Tooltip label={muted ? t("unmute") : t("mute")}>
                <ActionIcon
                  variant="default"
                  size={44}
                  radius="xl"
                  aria-label={muted ? t("unmute") : t("mute")}
                  // It is said above: the talk is being opened.
                  data-reason-shown
                  disabled={phase !== "open"}
                  onClick={() => {
                    talk.current?.mute(!muted);
                    setMuted(!muted);
                  }}
                >
                  {muted ? (
                    <IconMicrophoneOff size={20} stroke={1.7} aria-hidden="true" />
                  ) : (
                    <IconMicrophone size={20} stroke={1.7} aria-hidden="true" />
                  )}
                </ActionIcon>
              </Tooltip>
              <Button
                size="md"
                radius="xl"
                color="red"
                leftSection={<IconPhoneOff size={18} aria-hidden="true" />}
                onClick={() => {
                  over();
                  setEnded({ why: "you" });
                }}
              >
                {t("end")}
              </Button>
            </>
          )}
        </div>
        {cost && (
          <span className="text-xs text-muted">
            {t("cost", {
              cost: format.number(cost.micros / 1e6, {
                style: "currency",
                currency: cost.currency,
                maximumFractionDigits: 3,
              }),
            })}
          </span>
        )}
      </div>
      {sights && phase !== "idle" && (
        <Shown ready={phase === "open" && listens} send={(jpeg) => talk.current?.show(jpeg)} />
      )}
      {failed && (
        <Alert color="red" title={t("failed")}>
          {failed}
        </Alert>
      )}
      {ended && ended.why !== "you" && (
        <Alert color={ended.why === "service" ? "red" : "yellow"} title={t(`ended.${ended.why}`)}>
          {ended.detail ?? t(`endedHow.${ended.why}`, { minutes: longest })}
        </Alert>
      )}
      {waits.length > 0 && (
        <Alert color="yellow" title={t("waitsTitle")}>
          <div className="flex flex-col items-start gap-2">
            {waits.map((r) => (
              <Opened key={r.run} request={r} />
            ))}
          </div>
        </Alert>
      )}
      {turns.length > 0 && (
        <div
          ref={lines}
          className="talk-lines"
          aria-live="polite"
          tabIndex={0}
          role="log"
          aria-label={t("written")}
        >
          {turns.map((turn) => (
            <Turn key={turn.turn} turn={turn} />
          ))}
        </div>
      )}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="m-0 min-w-0 flex-[1_1_320px] text-xs text-muted">{t("kept", { minutes: longest })}</p>
        <Button
          size="xs"
          variant="subtle"
          leftSection={<IconSettings size={14} aria-hidden="true" />}
          onClick={() => openSettings("voice")}
        >
          {t("choose")}
        </Button>
      </div>
    </div>
  );
}

/** The camera or the screen, shown to the model that talks (ADR-0204). What it is sent is what is seen here. */
function Shown({ ready, send }: { ready: boolean; send: (jpeg: string) => void }) {
  const t = useTranslations("talk.show");
  const [shown, setShown] = useState<{ sight: Sight; stream: MediaStream; front: boolean } | null>(null);
  const [failed, setFailed] = useState<"denied" | "unavailable" | null>(null);
  const [cameras, setCameras] = useState(0);
  const video = useRef<HTMLVideoElement>(null);
  const sending = useRef(send);
  /** Counts what was asked for: a camera that opens once the person asked for something else is let go. */
  const nth = useRef(0);
  useEffect(() => {
    sending.current = send;
  });

  const show = async (sight: Sight, front = false) => {
    const mine = ++nth.current;
    setFailed(null);
    // A phone opens one camera at a time.
    if (shown?.sight === "camera") setShown(null);
    try {
      const stream = await openSight(sight, front);
      if (nth.current !== mine) return stream?.getTracks().forEach((track) => track.stop());
      if (stream) setShown({ sight, stream, front });
      if (stream && sight === "camera") {
        const devices = await navigator.mediaDevices.enumerateDevices();
        setCameras(devices.filter((d) => d.kind === "videoinput").length);
      }
    } catch (e) {
      if (nth.current === mine) setFailed(e instanceof SightError ? e.reason : "unavailable");
    }
  };
  const stop = () => {
    nth.current += 1;
    setShown(null);
  };

  useEffect(
    () => () => {
      nth.current += 1;
    },
    [],
  );
  useEffect(() => {
    const seen = video.current;
    if (!shown || !seen) return;
    seen.srcObject = shown.stream;
    void seen.play().catch(() => undefined);
    // Stopped from the browser's own bar.
    const track = shown.stream.getVideoTracks()[0];
    const ended = () => setShown(null);
    track?.addEventListener("ended", ended);
    return () => {
      track?.removeEventListener("ended", ended);
      shown.stream.getTracks().forEach((each) => each.stop());
      seen.srcObject = null;
    };
  }, [shown]);
  useEffect(() => {
    if (!shown || !ready || !video.current) return;
    return watch(video.current, (jpeg) => sending.current(jpeg));
  }, [shown, ready]);

  return (
    <div className="flex flex-col items-center gap-3">
      <div className="flex flex-wrap items-center justify-center gap-2">
        {canShow("camera") && (
          <Button
            size="xs"
            variant="default"
            leftSection={
              shown?.sight === "camera" ? (
                <IconCameraOff size={15} aria-hidden="true" />
              ) : (
                <IconCamera size={15} aria-hidden="true" />
              )
            }
            onClick={() => (shown?.sight === "camera" ? stop() : void show("camera"))}
          >
            {shown?.sight === "camera" ? t("stopCamera") : t("camera")}
          </Button>
        )}
        {shown?.sight === "camera" && cameras > 1 && (
          <Button
            size="xs"
            variant="default"
            leftSection={<IconCameraRotate size={15} aria-hidden="true" />}
            onClick={() => void show("camera", !shown.front)}
          >
            {t("turn")}
          </Button>
        )}
        {canShow("screen") && (
          <Button
            size="xs"
            variant="default"
            leftSection={
              shown?.sight === "screen" ? (
                <IconScreenShareOff size={15} aria-hidden="true" />
              ) : (
                <IconScreenShare size={15} aria-hidden="true" />
              )
            }
            onClick={() => (shown?.sight === "screen" ? stop() : void show("screen"))}
          >
            {shown?.sight === "screen" ? t("stopScreen") : t("screen")}
          </Button>
        )}
      </div>
      {failed && <Alert color="red">{t(failed)}</Alert>}
      {shown && (
        <figure className="m-0 flex flex-col items-center gap-1.5">
          <video ref={video} muted playsInline className="talk-shown" aria-label={t("seen")} />
          <figcaption className="text-center text-xs text-muted">{t("about")}</figcaption>
        </figure>
      )}
    </div>
  );
}

/** In a tab of its own: leaving this window would end the talk. */
function Opened({ request }: { request: TalkRequest }) {
  const base = process.env.NEXT_PUBLIC_BASE_PATH ?? "";
  return (
    <a
      href={`${base}/requests/${request.run}`}
      target="_blank"
      rel="noreferrer"
      className="inline-flex items-center gap-1.5 text-sm underline"
    >
      <span dir="auto">{request.request}</span>
      <IconExternalLink size={14} className="shrink-0" aria-hidden="true" />
    </a>
  );
}

const COLOURS = { working: "accent", waits: "yellow", done: "teal", failed: "red" } as const;

function Turn({ turn }: { turn: TalkTurn }) {
  const t = useTranslations("talk");
  return (
    <>
      {turn.said && (
        <p className="talk-line" data-own dir="auto">
          {turn.said}
        </p>
      )}
      {turn.requests.map((r) => (
        <div key={r.run} className="talk-request">
          <span className="flex items-start justify-between gap-3">
            <span className="text-xs text-muted">{t("asked")}</span>
            <InfoBadge
              info={t(`stateInfo.${r.state}`)}
              size="sm"
              variant="light"
              color={COLOURS[r.state]}
              leftSection={r.state === "working" ? <Loader size={9} aria-hidden="true" /> : undefined}
            >
              {t(`state.${r.state}`)}
            </InfoBadge>
          </span>
          <Opened request={r} />
        </div>
      ))}
      {turn.saying && (
        <p className="talk-line" dir="auto">
          {turn.saying}
        </p>
      )}
    </>
  );
}
