"use client";

import { ActionIcon, CloseButton, Progress, Textarea, Tooltip } from "@mantine/core";
import {
  IconArrowUp,
  IconMicrophone,
  IconPaperclip,
  IconPlayerStopFilled,
  IconPlus,
  IconVolumeOff,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { transcribeAudio, useVoiceSettings, type RecentRequest } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { MicrophoneError, record, type Recording } from "@/lib/recorder";
import { speaker, useSpeaking } from "@/lib/speaker";
import { useUi } from "@/lib/store";
import { AutomationTemplates, BLANK } from "./AutomationTemplates";
import { DisabledReason } from "./Explain";
import { RecentRequests } from "./RecentRequests";

/** Minimal typing for the Web Speech API (not in lib.dom for all engines). */
interface SpeechRecognitionLike {
  lang: string;
  interimResults: boolean;
  continuous: boolean;
  onresult:
    ((e: { results: ArrayLike<ArrayLike<{ transcript: string }> & { isFinal: boolean }> }) => void) | null;
  onend: (() => void) | null;
  onerror: (() => void) | null;
  start(): void;
  stop(): void;
}

function speechRecognitionCtor(): (new () => SpeechRecognitionLike) | null {
  if (typeof window === "undefined") return null;
  const w = window as unknown as Record<string, unknown>;
  return (w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null) as
    (new () => SpeechRecognitionLike) | null;
}

export interface ComposerProps {
  /** Whether the agent runtime can accept requests (a model provider is configured). */
  canSend: boolean;
  busy: boolean;
  locale: string;
  /** Attachments are offered only when file storage is available to receive them. */
  attachments?: boolean;
  /** Progress (0..1) of the attachments being uploaded before the message is sent. */
  uploading?: number | null;
  onSend?: (text: string, files: File[], newTopic: boolean) => void;
  onStop?: () => void;
  /** While busy, sending adds an instruction to the request in progress. */
  onSteer?: (text: string) => void;
  /** Reopens a past request (the history button is shown when given). */
  onOpenRecent?: (r: RecentRequest) => void;
}

export function Composer({
  canSend,
  busy,
  locale,
  attachments = false,
  uploading = null,
  onSend,
  onStop,
  onSteer,
  onOpenRecent,
}: ComposerProps) {
  const t = useTranslations("composer");
  const tc = useTranslations();
  const [text, setText] = useState("");
  const [files, setFiles] = useState<File[]>([]);
  const [dragging, setDragging] = useState(false);
  const [newTopic, setNewTopic] = useState(false);
  const [listening, setListening] = useState(false);
  const [voiceNote, setVoiceNote] = useState<string | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const recognition = useRef<SpeechRecognitionLike | null>(null);
  const recording = useRef<Recording | null>(null);
  const setPresence = useUi((s) => s.setPresence);
  const listenRequest = useUi((s) => s.listenRequest);
  const composerDraft = useUi((s) => s.composerDraft);
  const setComposerDraft = useUi((s) => s.setComposerDraft);
  const templates = useUi((s) => s.automationTemplates);
  const setTemplates = useUi((s) => s.setAutomationTemplates);
  const input = useRef<HTMLTextAreaElement>(null);
  // A template was picked: its first blank is selected, to type over it.
  const selectBlank = useRef(false);
  useEffect(() => {
    if (!selectBlank.current) return;
    selectBlank.current = false;
    const el = input.current;
    if (!el) return;
    el.focus();
    const at = text.indexOf(BLANK);
    if (at >= 0) el.setSelectionRange(at, at + BLANK.length);
  }, [text]);
  const voice = useVoiceSettings();
  const mode = voice.data?.mode ?? "system";
  const conversation = voice.data?.conversation ?? false;
  const speaking = useSpeaking();
  // The latest values, for callbacks that outlive a render (recognition, recording).
  const latest = useRef({ text, files, newTopic, busy, canSend, conversation });
  useEffect(() => {
    latest.current = { text, files, newTopic, busy, canSend, conversation };
  });

  // A request prepared elsewhere replaces the text, for the person to read, change and send.
  useEffect(() => {
    if (composerDraft === null) return;
    setComposerDraft(null);
    queueMicrotask(() => setText(composerDraft));
  }, [composerDraft, setComposerDraft]);

  const addFiles = useCallback((list: FileList | File[]) => {
    const incoming = Array.from(list);
    setFiles((prev) => [
      ...prev,
      ...incoming.filter((f) => !prev.some((p) => p.name === f.name && p.size === f.size)),
    ]);
  }, []);

  // Window-level drag & drop so files can be dropped anywhere on the presence screen.
  useEffect(() => {
    if (!attachments) return;
    let depth = 0;
    const enter = (e: DragEvent) => {
      if (!e.dataTransfer?.types.includes("Files")) return;
      depth++;
      setDragging(true);
    };
    const leave = () => {
      depth = Math.max(0, depth - 1);
      if (depth === 0) setDragging(false);
    };
    const over = (e: DragEvent) => e.preventDefault();
    const drop = (e: DragEvent) => {
      e.preventDefault();
      depth = 0;
      setDragging(false);
      if (e.dataTransfer?.files.length) addFiles(e.dataTransfer.files);
    };
    window.addEventListener("dragenter", enter);
    window.addEventListener("dragleave", leave);
    window.addEventListener("dragover", over);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragenter", enter);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("dragover", over);
      window.removeEventListener("drop", drop);
    };
  }, [addFiles, attachments]);

  /** Sends a message (or steers the request in progress), as the send button does. */
  const submitText = useCallback(
    (value: string) => {
      const l = latest.current;
      if (l.busy) {
        if (uploading !== null || !onSteer || !value.trim()) return;
        onSteer(value.trim());
        setText("");
        return;
      }
      if (!l.canSend || (!value.trim() && l.files.length === 0)) return;
      onSend?.(value.trim(), l.files, l.newTopic);
      setText("");
      setFiles([]);
      setNewTopic(false);
    },
    [onSend, onSteer, uploading],
  );

  /** What was said: sent at once in a conversation, otherwise left to read over. */
  const heard = useCallback(
    (value: string) => {
      if (latest.current.conversation && value.trim()) submitText(value);
      else setText(value);
    },
    [submitText],
  );

  // The browser's own recognition (system mode).
  const listenWithBrowser = useCallback(() => {
    const Ctor = speechRecognitionCtor();
    if (!Ctor) {
      setVoiceNote(t("micUnsupported"));
      return;
    }
    setVoiceNote(t("micPrivacy"));
    const rec = new Ctor();
    rec.lang = locale;
    rec.interimResults = true;
    rec.continuous = false;
    const base = latest.current.text ? `${latest.current.text.trimEnd()} ` : "";
    let said = "";
    rec.onresult = (e) => {
      said = Array.from(e.results)
        .map((r) => r[0]?.transcript ?? "")
        .join("");
      setText(base + said);
      setPresence("transcribing");
    };
    rec.onend = () => {
      recognition.current = null;
      setListening(false);
      setPresence("idle");
      if (said.trim()) heard(base + said);
    };
    rec.onerror = () => {
      said = "";
      setListening(false);
      setPresence("idle");
    };
    recognition.current = rec;
    rec.start();
    setListening(true);
    setPresence("listening");
  }, [heard, locale, setPresence, t]);

  // A recording turned into text on the server (the instance's voice or a provider).
  const listenWithServer = useCallback(async () => {
    const base = latest.current.text ? `${latest.current.text.trimEnd()} ` : "";
    try {
      recording.current = await record((audio) => {
        recording.current = null;
        setListening(false);
        if (!audio) {
          setPresence("idle");
          return;
        }
        setPresence("transcribing");
        transcribeAudio(audio, locale.split("-")[0])
          .then((said) => {
            if (said.trim()) heard(base + said.trim());
          })
          .catch((e: unknown) => setVoiceNote(errorMessage(e, tc)))
          .finally(() => setPresence("idle"));
      });
      setVoiceNote(null);
      setListening(true);
      setPresence("listening");
    } catch (e) {
      setVoiceNote(e instanceof MicrophoneError ? t(`micError.${e.reason}`) : t("micUnsupported"));
    }
  }, [heard, locale, setPresence, t, tc]);

  const startListening = useCallback(() => {
    // Speaking over the assistant stops it.
    speaker.stop();
    if (mode === "system") listenWithBrowser();
    else void listenWithServer();
  }, [listenWithBrowser, listenWithServer, mode]);

  const toggleMic = () => {
    if (listening) {
      recognition.current?.stop();
      recording.current?.stop();
      return;
    }
    startListening();
  };

  // A conversation goes on: listen again once the answer was read.
  const lastRequest = useRef(listenRequest);
  useEffect(() => {
    if (listenRequest === lastRequest.current) return;
    lastRequest.current = listenRequest;
    if (!recognition.current && !recording.current) queueMicrotask(startListening);
  }, [listenRequest, startListening]);

  // Leaving the page releases the microphone.
  useEffect(
    () => () => {
      recognition.current?.stop();
      recording.current?.cancel();
    },
    [],
  );

  const submit = (e?: FormEvent) => {
    e?.preventDefault();
    submitText(text);
  };

  const empty = !text.trim() && files.length === 0;

  // Toasts and the demo's note stay above the composer on narrow screens (globals.css).
  const bar = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = bar.current;
    if (!el) return;
    const root = document.documentElement;
    const observer = new ResizeObserver(() =>
      root.style.setProperty("--composer-height", `${el.offsetHeight}px`),
    );
    observer.observe(el);
    return () => {
      observer.disconnect();
      root.style.removeProperty("--composer-height");
    };
  }, []);

  return (
    <div
      ref={bar}
      className="pointer-events-none fixed inset-x-0 bottom-0 z-[4] flex flex-col items-center gap-2.5 bg-gradient-to-b from-transparent to-bg to-35% px-5 pb-[max(16px,env(safe-area-inset-bottom))] pt-5 max-sm:px-3"
    >
      {dragging && (
        <div className="pointer-events-none fixed inset-0 z-30 grid place-items-center bg-bg/70 backdrop-blur-sm">
          <div className="rounded-2xl border border-dashed border-accent px-8 py-6 text-accent">
            {t("drop")}
          </div>
        </div>
      )}
      <form
        onSubmit={submit}
        className="pointer-events-auto w-full max-w-[680px] rounded-[22px] border border-line bg-surface px-3 pb-2.5 pt-3.5 shadow-[var(--shadow)]"
      >
        {templates && (
          <AutomationTemplates
            onPick={(value) => {
              selectBlank.current = true;
              setText(value);
              setNewTopic(true);
              setTemplates(false);
            }}
            onClose={() => setTemplates(false)}
          />
        )}
        <Textarea
          ref={input}
          aria-label={t("label")}
          placeholder={busy && onSteer ? t("steerPlaceholder") : t("placeholder")}
          value={text}
          onChange={(e) => {
            // Typing over the assistant stops it.
            if (speaker.speaking) speaker.stop();
            setText(e.currentTarget.value);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) submit();
          }}
          autosize
          minRows={2}
          maxRows={8}
          variant="unstyled"
          styles={{ input: { fontSize: 15, lineHeight: 1.5, paddingInline: 8 } }}
        />
        {files.length > 0 && (
          <ul className="flex flex-wrap gap-1.5 px-2 pb-1" aria-label={t("attach")}>
            {files.map((f) => (
              <li
                key={`${f.name}-${f.size}`}
                className="flex items-center gap-1 rounded-lg bg-surface-2 py-0.5 pl-2 pr-0.5 text-xs text-muted"
              >
                {f.name}
                <CloseButton
                  size="xs"
                  aria-label={t("remove", { name: f.name })}
                  onClick={() => setFiles((prev) => prev.filter((p) => p !== f))}
                />
              </li>
            ))}
          </ul>
        )}
        {uploading !== null && (
          <div className="flex items-center gap-2 px-2 pb-1" role="status">
            <Progress
              className="flex-1"
              size="xs"
              color="accent"
              value={Math.round(uploading * 100)}
              aria-label={t("uploading")}
            />
            <span className="text-[11px] text-muted">{t("uploading")}</span>
          </div>
        )}
        {voiceNote && (
          <p className="px-2 pb-1 text-[11px] text-muted" role="status">
            {voiceNote}
          </p>
        )}
        <div className="flex items-center gap-1.5">
          {attachments && (
            <>
              <input
                ref={fileInput}
                type="file"
                multiple
                hidden
                onChange={(e) => {
                  if (e.currentTarget.files) addFiles(e.currentTarget.files);
                  e.currentTarget.value = "";
                }}
              />
              <Tooltip label={t("attach")}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  size={35}
                  aria-label={t("attach")}
                  onClick={() => fileInput.current?.click()}
                >
                  <IconPaperclip size={20} stroke={1.6} />
                </ActionIcon>
              </Tooltip>
            </>
          )}
          <Tooltip label={listening ? t("micStop") : t("mic")}>
            <ActionIcon
              variant={listening ? "light" : "subtle"}
              color={listening ? "accent" : "gray"}
              size={35}
              aria-label={listening ? t("micStop") : t("mic")}
              aria-pressed={listening}
              onClick={toggleMic}
            >
              <IconMicrophone size={20} stroke={1.6} />
            </ActionIcon>
          </Tooltip>
          {speaking && (
            <Tooltip label={t("stopReading")}>
              <ActionIcon
                variant="light"
                color="accent"
                size={35}
                aria-label={t("stopReading")}
                onClick={() => speaker.stop()}
              >
                <IconVolumeOff size={20} stroke={1.6} />
              </ActionIcon>
            </Tooltip>
          )}
          <Tooltip label={newTopic ? t("newTopicActive") : t("newTopic")}>
            <ActionIcon
              variant={newTopic ? "light" : "subtle"}
              color={newTopic ? "accent" : "gray"}
              size={35}
              aria-label={t("newTopic")}
              aria-pressed={newTopic}
              onClick={() => setNewTopic((v) => !v)}
            >
              <IconPlus size={20} stroke={1.6} />
            </ActionIcon>
          </Tooltip>
          {onOpenRecent && <RecentRequests onOpen={onOpenRecent} />}
          <span className="ml-auto hidden text-[11px] text-muted sm:inline">{t("sendHint")}</span>
          {busy ? (
            <>
              {onSteer && text.trim() && (
                <Tooltip label={t("steer")}>
                  <ActionIcon type="submit" variant="light" size={38} radius={13} aria-label={t("steer")}>
                    <IconArrowUp size={20} stroke={1.8} />
                  </ActionIcon>
                </Tooltip>
              )}
              <ActionIcon size={38} radius={13} aria-label={t("stop")} onClick={onStop}>
                <IconPlayerStopFilled size={18} />
              </ActionIcon>
            </>
          ) : (
            <DisabledReason reason={!canSend ? t("unavailable") : empty ? t("empty") : null}>
              <ActionIcon
                type="submit"
                size={38}
                radius={13}
                aria-label={t("send")}
                disabled={!canSend || empty}
              >
                <IconArrowUp size={20} stroke={1.8} />
              </ActionIcon>
            </DisabledReason>
          )}
        </div>
        {!canSend && <p className="px-2 pt-1 text-[11px] text-muted">{t("unavailable")}</p>}
      </form>
    </div>
  );
}
