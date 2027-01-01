"use client";

import "./interpreter.css";
import { ActionIcon, Button, Loader, Switch, TextInput, Tooltip, UnstyledButton } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useMediaQuery } from "@mantine/hooks";
import {
  IconArrowUp,
  IconKeyboard,
  IconMicrophone,
  IconRefresh,
  IconVolume,
  IconVolumeOff,
} from "@tabler/icons-react";
import { useMutation } from "@tanstack/react-query";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import {
  MAX_CHARACTERS,
  other,
  ownName,
  readBy,
  speechTag,
  withLanguage,
  type Line,
  type Pair,
  type Side,
} from "@bragnan/client/interpreter";
import { unwrap } from "@bragnan/sdk";
import { useOffered } from "@/lib/access";
import { api, useAgentReady, useMe, useVoiceSettings } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useInterpreterChoices } from "@/lib/interpreter";
import { nameOf } from "@/lib/reference";
import { isTerminal, useRunStream, type RunView } from "@/lib/runStream";
import { NoVoice, speaker, useSpeaking } from "@/lib/speaker";
import { useUi } from "@/lib/store";
import { BrowserVoice } from "../composer/BrowserVoice";
import { useVoice, type Voice } from "../composer/useVoice";
import { VoiceTrouble } from "../composer/VoiceTrouble";
import { VoicePill } from "../composer/VoicePill";
import { DisabledReason } from "../Explain";
import { useHoldsEscape } from "../FormModal";
import { LargeWindow } from "../LargeWindow";
import { SpokenLanguageSelect } from "../SpokenLanguageSelect";

/** What somebody said, on its way. */
type Said = { side: Side; pair: Pair; said: string };

const SIDES = [0, 1] as const;

/** Two people, two languages, one device (ADR-0201): each speaks on their side, the other hears it in their own. */
export default function Interpreter() {
  const t = useTranslations("interpreter");
  const setOpen = useUi((s) => s.setInterpreterOpen);
  const close = () => setOpen(false);
  const me = useMe();
  const offered = useOffered("interpreter");
  useHoldsEscape(true, close);
  return (
    <LargeWindow
      opened
      onClose={close}
      closeOnEscape={false}
      size={1080}
      title={
        <span className="flex flex-col gap-1.5">
          <span className="text-[19px] font-semibold leading-tight tracking-[-0.4px]">{t("title")}</span>
          <span className="block text-xs leading-snug text-muted">{t("about")}</span>
        </span>
      }
    >
      {offered ? <Talk /> : me.isSuccess && <Alert color="gray">{t("off")}</Alert>}
    </LargeWindow>
  );
}

function Talk() {
  const t = useTranslations("interpreter");
  const tc = useTranslations();
  const locale = useLocale();
  const phone = useMediaQuery("(max-width: 640px)", false, { getInitialValueInEffect: false });
  const settings = useVoiceSettings().data;
  const agent = useAgentReady();
  const [{ pair, aloud, turns, across }, choose] = useInterpreterChoices(locale);
  const [lines, setLines] = useState<Line[]>([]);
  /** The words of the last line, as they come. */
  const [coming, setComing] = useState("");
  const [failed, setFailed] = useState<(Said & { why: string }) | null>(null);
  const [note, setNote] = useState<string | null>(null);
  /** Who is listened to, or was last. */
  const [listened, setListened] = useState<Side>(0);
  const said = useRef<Said | null>(null);
  /** What was said before is understood with it. A conversation that is gone is begun again. */
  const conversation = useRef<string | null>(null);

  const ask = useMutation({
    mutationFn: ({ side, pair, said }: Said) =>
      unwrap(
        api.POST("/api/v1/voice/interpret", {
          body: {
            text: said,
            from: pair[side],
            to: pair[other(side)],
            conversation_id: conversation.current,
          },
        }),
      ),
    onSuccess: ({ run }, { side, pair, said }) => {
      conversation.current = run.conversation_id;
      setLines((all) => [...all, { run: run.id, side, pair, said, interpreted: null }]);
    },
    onError: (e, what) => {
      conversation.current = null;
      setFailed({ ...what, why: errorMessage(e, tc) });
    },
  });
  const last = lines.at(-1);
  const followed = last?.interpreted === null ? last : undefined;
  const working = ask.isPending || followed !== undefined;

  const say = (what: Said) => {
    if (!what.said.trim()) return;
    speaker.stop();
    setFailed(null);
    setNote(null);
    setComing("");
    ask.mutate(what);
  };
  const voice = useVoice(locale, (words) => {
    if (said.current) say({ ...said.current, said: words });
  });
  const listen = (side: Side) => {
    said.current = { side, pair, said: "" };
    setListened(side);
    setNote(null);
    voice.start({ pauses: true, language: speechTag(pair[side]) });
  };
  /** The latest of it, for what ends long after: a line that was read. */
  const latest = useRef({ listen, turns });
  useEffect(() => {
    latest.current = { listen, turns };
  });

  /** Reads what a side has of a line; `then`: it was just interpreted, and the talk goes on. */
  const read = (text: string, code: string, then?: () => void) => {
    setNote(null);
    void speaker.speak(text, {
      mode: settings?.speak_mode ?? settings?.mode ?? "system",
      lang: speechTag(code),
      rate: settings?.rate ?? 1,
      voice: settings?.voice,
      onlyLang: true,
      onEnd: then,
      onError: (e) =>
        setNote(
          e instanceof NoVoice
            ? t("noVoice", { language: nameOf("language", code, locale) })
            : errorMessage(e, tc),
        ),
    });
  };

  const over = (line: Line, view: RunView) => {
    const text = view.text.trim();
    if (view.phase !== "succeeded" || !text) {
      setLines((all) => all.filter((l) => l.run !== line.run));
      setFailed({ ...line, why: view.phase === "cancelled" ? t("stopped") : (view.error?.message ?? "") });
      return;
    }
    setLines((all) => all.map((l) => (l.run === line.run ? { ...l, interpreted: text } : l)));
    const answer = () => {
      if (latest.current.turns) latest.current.listen(other(line.side));
    };
    if (aloud) read(text, line.pair[other(line.side)], answer);
    else answer();
  };

  useHoldsEscape(voice.toRead !== null, () => voice.toRead?.leave());
  // Closed: nobody is spoken to any more.
  useEffect(() => () => speaker.stop(), []);

  const missing = !agent.loading && !agent.ready;
  const off = missing ? tc("composer.unavailable") : working ? t("wait") : null;
  return (
    <div className="flex flex-col gap-4" data-testid="interpreter">
      {missing && <Alert color="yellow">{tc("composer.unavailable")}</Alert>}
      {followed && (
        <Follow
          key={followed.run}
          line={followed}
          onWords={setComing}
          onOver={(view) => over(followed, view)}
        />
      )}
      <div className="interpreter-sides" data-across={(phone && across) || undefined}>
        {SIDES.map((side) => (
          <OneSide
            key={side}
            side={side}
            code={pair[side]}
            lines={lines}
            coming={coming}
            waits={ask.isPending ? ask.variables : undefined}
            voice={voice}
            listened={listened === side && voice.phase !== "idle"}
            taken={voice.phase !== "idle"}
            off={off}
            onCode={(code) => choose({ pair: withLanguage(pair, side, code) })}
            onListen={() => listen(side)}
            onType={(text) => say({ side, pair, said: text })}
            onRead={read}
          />
        ))}
      </div>
      <BrowserVoice toRead={voice.toRead} />
      <VoiceTrouble voice={note ? { note, stuck: null, kept: null } : voice} />
      {failed && (
        <Alert color="red" title={t("failed")}>
          <div className="flex flex-wrap items-center justify-between gap-3">
            <span className="min-w-0 flex-[1_1_220px]">{failed.why}</span>
            <DisabledReason reason={working ? t("wait") : null}>
              <Button size="xs" variant="default" disabled={working} onClick={() => say(failed)}>
                {t("retry")}
              </Button>
            </DisabledReason>
          </div>
        </Alert>
      )}
      <div className="flex flex-wrap items-start gap-x-8 gap-y-3">
        <Switch
          label={t("aloud")}
          description={t("aloudHint")}
          checked={aloud}
          onChange={(e) => {
            if (!e.currentTarget.checked) speaker.stop();
            choose({ aloud: e.currentTarget.checked });
          }}
        />
        <Switch
          label={t("turns")}
          description={t("turnsHint")}
          checked={turns}
          onChange={(e) => choose({ turns: e.currentTarget.checked })}
        />
        {phone && (
          <Switch
            label={t("across")}
            description={t("acrossHint")}
            checked={across}
            onChange={(e) => choose({ across: e.currentTarget.checked })}
          />
        )}
        {lines.length > 0 && (
          <DisabledReason reason={working ? t("wait") : null}>
            <Button
              size="xs"
              variant="default"
              className="ms-auto"
              leftSection={<IconRefresh size={14} aria-hidden="true" />}
              disabled={working}
              onClick={() => {
                speaker.stop();
                conversation.current = null;
                setLines([]);
                setFailed(null);
                setNote(null);
              }}
            >
              {t("again")}
            </Button>
          </DisabledReason>
        )}
      </div>
      <p className="m-0 text-xs text-muted">{t("private")}</p>
    </div>
  );
}

/** Follows the request that interprets a line, and says when it is over, once. */
function Follow({
  line,
  onWords,
  onOver,
}: {
  line: Line;
  onWords: (words: string) => void;
  onOver: (view: RunView) => void;
}) {
  const view = useRunStream(line.run, { quiet: true });
  const told = useRef(false);
  const tell = useEffectEvent((now: RunView) => {
    onWords(now.text);
    if (told.current || !isTerminal(now.phase)) return;
    told.current = true;
    onOver(now);
  });
  useEffect(() => tell(view), [view]);
  return null;
}

function OneSide({
  side,
  code,
  lines,
  coming,
  waits,
  voice,
  listened,
  taken,
  off,
  onCode,
  onListen,
  onType,
  onRead,
}: {
  side: Side;
  code: string;
  lines: Line[];
  coming: string;
  /** What was said and is not a request yet. */
  waits: Said | undefined;
  voice: Voice;
  /** This side is listened to. */
  listened: boolean;
  /** One of the two is. */
  taken: boolean;
  /** Why nobody can speak now. */
  off: string | null;
  onCode: (code: string) => void;
  onListen: () => void;
  onType: (text: string) => void;
  onRead: (text: string, code: string) => void;
}) {
  const t = useTranslations("interpreter");
  const locale = useLocale();
  const speaking = useSpeaking();
  const [typing, setTyping] = useState(false);
  const [text, setText] = useState("");
  const language = nameOf("language", code, locale);
  const box = useRef<HTMLOListElement>(null);
  const shown = [
    ...lines.map((line) => ({
      key: line.run,
      own: line.side === side,
      code: line.pair[side],
      text: readBy(line, side),
    })),
    ...(waits
      ? [{ key: "waits", own: waits.side === side, code, text: waits.side === side ? waits.said : null }]
      : []),
  ];
  // The last words stay in sight.
  useEffect(() => {
    box.current?.scrollTo({ top: box.current.scrollHeight });
  }, [shown.length, coming]);
  return (
    <section
      className="interpreter-side"
      data-side={side === 0 ? "mine" : "theirs"}
      aria-label={t(side === 0 ? "mine" : "theirs")}
    >
      <DisabledReason reason={taken ? t("listening") : null} className="block">
        <SpokenLanguageSelect
          label={t(side === 0 ? "mine" : "theirs")}
          value={code}
          onChange={onCode}
          disabled={taken}
        />
      </DisabledReason>
      <ol ref={box} className="interpreter-lines" aria-live="polite">
        {shown.length === 0 && !listened && <li className="interpreter-empty">{t("empty")}</li>}
        {shown.map((l, i) => {
          const words = l.text ?? (i === lines.length - 1 && !waits ? coming : "");
          return (
            <li key={l.key} data-own={l.own || undefined}>
              {words ? (
                <p lang={l.code} dir="auto">
                  {words}
                </p>
              ) : (
                <span className="flex items-center gap-2 text-sm text-muted" role="status">
                  <Loader size={14} aria-hidden="true" />
                  {t("working")}
                </span>
              )}
              {l.text !== null && (
                <Tooltip label={speaking ? t("stopReading") : t("read")}>
                  <ActionIcon
                    variant="subtle"
                    color="gray"
                    size={30}
                    aria-label={speaking ? t("stopReading") : t("read")}
                    onClick={() => (speaking ? speaker.stop() : onRead(words, l.code))}
                  >
                    {speaking ? (
                      <IconVolumeOff size={17} stroke={1.6} aria-hidden="true" />
                    ) : (
                      <IconVolume size={17} stroke={1.6} aria-hidden="true" />
                    )}
                  </ActionIcon>
                </Tooltip>
              )}
            </li>
          );
        })}
        {listened && voice.interim && (
          <li data-own>
            <p lang={code} dir="auto" className="text-muted">
              {voice.interim}
            </p>
          </li>
        )}
      </ol>
      <div className="interpreter-foot">
        {listened && voice.phase !== "idle" ? (
          <VoicePill
            phase={voice.phase}
            meter={voice.meter}
            focus
            onFinish={voice.finish}
            onCancel={voice.cancel}
          />
        ) : typing ? (
          <form
            className="flex w-full items-center gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (off || taken || !text.trim()) return;
              onType(text.trim());
              setText("");
            }}
          >
            <TextInput
              className="flex-1"
              autoFocus
              lang={code}
              dir="auto"
              maxLength={MAX_CHARACTERS}
              aria-label={t("write", { language })}
              placeholder={t("write", { language })}
              value={text}
              onChange={(e) => setText(e.currentTarget.value)}
            />
            <DisabledReason reason={off}>
              <ActionIcon type="submit" size={36} radius={12} aria-label={t("say")} disabled={!!off || taken}>
                <IconArrowUp size={18} stroke={1.8} aria-hidden="true" />
              </ActionIcon>
            </DisabledReason>
            <Tooltip label={t("speak", { language })}>
              <ActionIcon
                variant="subtle"
                color="gray"
                size={36}
                aria-label={t("speak", { language })}
                onClick={() => setTyping(false)}
              >
                <IconMicrophone size={18} stroke={1.6} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </form>
        ) : (
          <>
            <DisabledReason reason={off ?? (taken ? t("listening") : null)}>
              <UnstyledButton
                className="interpreter-speak"
                aria-label={t("speak", { language })}
                disabled={!!off || taken}
                onClick={onListen}
              >
                <IconMicrophone size={22} stroke={1.7} aria-hidden="true" />
                {/* Read by somebody who may know no other language: the name it has there. */}
                <span lang={code}>{ownName(code)}</span>
              </UnstyledButton>
            </DisabledReason>
            <DisabledReason reason={taken ? t("listening") : null}>
              <Tooltip label={t("type", { language })} disabled={taken}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  size={40}
                  radius="xl"
                  aria-label={t("type", { language })}
                  disabled={taken}
                  onClick={() => setTyping(true)}
                >
                  <IconKeyboard size={20} stroke={1.6} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </DisabledReason>
          </>
        )}
      </div>
    </section>
  );
}
