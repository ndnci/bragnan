"use client";

import { ActionIcon, CloseButton, Progress, Textarea, Tooltip } from "@mantine/core";
import {
  IconArrowUp,
  IconMicrophone,
  IconPaperclip,
  IconPlayerStopFilled,
  IconPlus,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import type { RecentRequest } from "@/lib/api";
import { useUi } from "@/lib/store";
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
  const [text, setText] = useState("");
  const [files, setFiles] = useState<File[]>([]);
  const [dragging, setDragging] = useState(false);
  const [newTopic, setNewTopic] = useState(false);
  const [listening, setListening] = useState(false);
  const [voiceNote, setVoiceNote] = useState<string | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const recognition = useRef<SpeechRecognitionLike | null>(null);
  const setPresence = useUi((s) => s.setPresence);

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

  const toggleMic = () => {
    if (listening) {
      recognition.current?.stop();
      return;
    }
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
    const base = text ? `${text.trimEnd()} ` : "";
    rec.onresult = (e) => {
      const transcript = Array.from(e.results)
        .map((r) => r[0]?.transcript ?? "")
        .join("");
      setText(base + transcript);
      setPresence("transcribing");
    };
    rec.onend = () => {
      setListening(false);
      setPresence("idle");
    };
    rec.onerror = () => {
      setListening(false);
      setPresence("idle");
    };
    recognition.current = rec;
    rec.start();
    setListening(true);
    setPresence("listening");
  };

  const submit = (e?: FormEvent) => {
    e?.preventDefault();
    if (busy) {
      if (uploading !== null || !onSteer || !text.trim()) return;
      onSteer(text.trim());
      setText("");
      return;
    }
    if (!canSend || (!text.trim() && files.length === 0)) return;
    onSend?.(text.trim(), files, newTopic);
    setText("");
    setFiles([]);
    setNewTopic(false);
  };

  return (
    <div className="pointer-events-none fixed inset-x-0 bottom-0 z-[4] flex flex-col items-center gap-2.5 bg-gradient-to-b from-transparent to-bg to-35% px-5 pb-[max(16px,env(safe-area-inset-bottom))] pt-5 max-sm:px-3">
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
        <Textarea
          aria-label={t("label")}
          placeholder={busy && onSteer ? t("steerPlaceholder") : t("placeholder")}
          value={text}
          onChange={(e) => setText(e.currentTarget.value)}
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
            <Tooltip label={canSend ? t("send") : t("unavailable")} multiline w={260} disabled={canSend}>
              <span>
                <ActionIcon type="submit" size={38} radius={13} aria-label={t("send")} disabled={!canSend}>
                  <IconArrowUp size={20} stroke={1.8} />
                </ActionIcon>
              </span>
            </Tooltip>
          )}
        </div>
        {!canSend && <p className="px-2 pt-1 text-[11px] text-muted">{t("unavailable")}</p>}
      </form>
    </div>
  );
}
