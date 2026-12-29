"use client";

import { editKind, isEditable, MAX_EDIT_BYTES, openText, place, savedText } from "@bragnan/client/edit";
import { namesOf, type Writer } from "@bragnan/client/together";
import { ApiError, unwrap } from "@bragnan/sdk";
import { Button, SegmentedControl } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconArrowLeft, IconDeviceFloppy, IconUsers } from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "next-intl";
import { useCallback, useDeferredValue, useEffect, useId, useMemo, useRef, useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { api, fileContentUrl, fileKeys, uploadFile, type FileEntry } from "@/lib/api";
import { forgetDraft, keepDraft, keptDraft } from "@/lib/fileDrafts";
import { startOver, type Together } from "@/lib/together";
import { DisabledReason, Explained } from "../../Explain";
import { Notes } from "../../answer/notes";
import { useHoldsEscape } from "../../FormModal";
import { Markdown } from "../../Markdown";
import { Notice } from "../../Notice";
import { Empty, PanelSkeleton, useNotify } from "../ui";
import { CodeArea, type Mark, type Offered } from "./CodeArea";
import { formatBytes } from "./format";
import { useIsNote, useNoteNames } from "./LinkedNotes";
import { NamePicker } from "./NamePicker";
import { useIsShared, useTogether } from "./useTogether";
import { saidHere } from "@/lib/errors";

/** Why a file has no Edit button to press, or null when it has. */
export function useWhyNotEditable(file: FileEntry): string | null {
  const t = useTranslations("files.editor");
  return file.size > MAX_EDIT_BYTES ? t("tooLarge", { size: formatBytes(MAX_EDIT_BYTES) }) : null;
}

/** Whether a file is a text this person may change. */
export function canEditText(f: FileEntry): boolean {
  return f.can_edit && !f.deleted_at && f.scan_status !== "infected" && isEditable(f.mime);
}

/** What was opened: a version of the file, its text, and how it is written back. */
interface Loaded {
  version: number;
  text: string;
  crlf: boolean;
  bom: boolean;
}

async function load(id: string, version: number): Promise<Loaded | null> {
  const res = await fetch(fileContentUrl(id, { version }), { credentials: "include" });
  if (!res.ok) throw new ApiError(res.status, undefined);
  const opened = openText(new Uint8Array(await res.arrayBuffer()));
  return opened && { version, ...opened };
}

/**
 * A text file edited in place (ADR-0110): as text, as Markdown with its result beside, or as code
 * with its colours. Each save is a new version of the file. What is not saved stays in this tab
 * until it is, whatever closes the editor.
 */
export function FileEditor({ file, onClose }: { file: FileEntry; onClose: () => void }) {
  const t = useTranslations("files.editor");
  const [opened, setOpened] = useState<Loaded | "loading" | "unreadable" | "failed">("loading");
  // Opened again, even at the same version: the editor starts afresh.
  const [times, setTimes] = useState(0);
  const { id, current_version: current } = file;

  const read = useCallback(
    (version: number) =>
      load(id, version).then(
        (loaded) => {
          setOpened(loaded ?? "unreadable");
          setTimes((n) => n + 1);
        },
        () => setOpened("failed"),
      ),
    [id],
  );
  // The version there was when the editor opened: a newer one is offered, never put in its place.
  const first = useRef(current);
  useEffect(() => {
    void read(first.current);
  }, [read]);

  const allowed = canEditText(file) && file.size <= MAX_EDIT_BYTES;
  if (!allowed || opened === "unreadable" || opened === "failed") {
    return (
      <div className="flex flex-col gap-4">
        <Back onClose={onClose} />
        <Empty>
          {t(opened === "failed" ? "failed" : opened === "unreadable" ? "notUtf8" : "notEditable")}
        </Empty>
      </div>
    );
  }
  if (opened === "loading") return <PanelSkeleton />;
  return <Editing key={times} file={file} opened={opened} onReload={read} onClose={onClose} />;
}

function Back({ onClose }: { onClose: () => void }) {
  const t = useTranslations("files.editor");
  return (
    <div>
      <Button
        size="compact-sm"
        variant="subtle"
        color="gray"
        leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
        onClick={onClose}
      >
        {t("close")}
      </Button>
    </div>
  );
}

type Show = "write" | "both" | "result";

/** The file has another version than the one the text was written from. */
function hasChanged(e: unknown): boolean {
  return e instanceof ApiError && e.fields.some((f) => f.code === "changed");
}

/** The cursors of the others, where they are in this text. */
function marksOf(room: Together | null, writers: Writer[], text: string): Mark[] {
  if (!room) return [];
  return writers.flatMap((w) => {
    const at = room.whereIs(w);
    return at === null ? [] : [{ id: w.client, name: w.name, at: Math.min(at, text.length) }];
  });
}

function Editing({
  file,
  opened,
  onReload,
  onClose,
}: {
  file: FileEntry;
  opened: Loaded;
  onReload: (version: number) => Promise<void>;
  onClose: () => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("files.editor");
  const tc = useTranslations("common");
  const format = useFormatter();
  const notify = useNotify();
  const qc = useQueryClient();
  const hint = useId();
  const { kind, lang } = editKind(file.name, file.mime);

  const [draft] = useState(() => keptDraft(file.id));
  // Written from another version than the one there is now: saving asks first.
  const [base, setBase] = useState(draft?.version ?? opened.version);
  const [saved, setSaved] = useState(opened.text);
  const [text, setText] = useState(draft?.text ?? opened.text);
  const [restored, setRestored] = useState(draft !== null && draft.text !== opened.text);
  const [changed, setChanged] = useState(base !== opened.version);
  const [busy, setBusy] = useState(false);
  const [show, setShow] = useState<Show>("write");
  const [at, setAt] = useState(0);
  const area = useRef<HTMLTextAreaElement>(null);
  const result = useDeferredValue(text);
  const dirty = text !== saved;
  const isNote = useIsNote(file);
  const names = useNoteNames(file);
  const [offered, setOffered] = useState<Offered | null>(null);

  // What was typed here alone and never saved is not mixed with what the others write: it is saved or left first.
  const shared = useIsShared(file) && draft === null;
  const [found, setFound] = useState(false);
  const known = useRef(base);
  const savedAs = (version: number, now: string) => {
    known.current = Math.max(known.current, version);
    setBase(version);
    setSaved(now);
    setChanged(false);
    setRestored(false);
    setFound(false);
  };
  const reopen = async () => {
    try {
      const now = await unwrap(api.GET("/api/v1/files/{id}", { params: { path: { id: file.id } } }));
      await qc.invalidateQueries({ queryKey: fileKeys.all });
      await onReload(now.current_version);
    } catch (e) {
      notify.error(e);
    }
  };
  const together = useTogether({
    file: file.id,
    opened,
    on: shared,
    area,
    text,
    onEnter: (now, room) => {
      setText(now);
      known.current = room.version;
      setBase(room.version);
      setFound(now !== opened.text);
      setChanged(now !== opened.text && room.version !== opened.version);
    },
    onText: setText,
    onSaved: (version) => {
      if (version <= known.current) return;
      known.current = version;
      void load(file.id, version).then((l) => l && savedAs(version, l.text), notify.error);
      void qc.invalidateQueries({ queryKey: fileKeys.all });
    },
    onOver: (unsent) => {
      if (unsent) keepDraft(file.id, { version: base, text });
      void reopen();
    },
  });
  const { room, writers } = together;
  const change = (now: string) => {
    setText(now);
    room?.write(now, area.current?.selectionStart ?? now.length);
  };
  // Saved somewhere else (another app, the assistant), and nothing here waits to be saved: everyone goes on from there.
  const behind = !!room && !dirty && !changed && file.current_version > base;
  const again = useRef(reopen);
  useEffect(() => {
    again.current = reopen;
  });
  useEffect(() => {
    if (!behind) return;
    // When it was saved from here, the word of it is on its way.
    const timer = setTimeout(() => void again.current(), 2_000);
    return () => clearTimeout(timer);
  }, [behind]);
  const form = useRef<HTMLFormElement>(null);
  // Taking back from the menu of the browser or of a phone: only what was typed here.
  useEffect(() => {
    const field = form.current;
    if (!room || !field) return;
    const onInput = (e: InputEvent) => {
      if (e.inputType !== "historyUndo" && e.inputType !== "historyRedo") return;
      e.preventDefault();
      if (e.inputType === "historyUndo") room.undo();
      else room.redo();
    };
    field.addEventListener("beforeinput", onInput);
    return () => field.removeEventListener("beforeinput", onInput);
  }, [room]);
  const marks = useMemo(() => marksOf(room, writers, text), [room, writers, text]);

  // Escape belongs to the text here: it must not close the panel over what is being written.
  useHoldsEscape(true);
  useEffect(() => {
    area.current?.focus({ preventScroll: true });
    area.current?.setSelectionRange(0, 0);
  }, []);
  // The draft follows what is typed, a moment later: leaving, reloading or a crash loses nothing.
  useEffect(() => {
    // In a room, the server keeps what is not saved, as long as it gets there.
    if (!dirty || (room && !together.cut)) {
      forgetDraft(file.id);
      return;
    }
    const keep = () => keepDraft(file.id, { version: base, text });
    const timer = setTimeout(keep, 300);
    // A reload or a closed tab runs no cleanup: what was typed since then is kept here.
    window.addEventListener("pagehide", keep);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("pagehide", keep);
      keep();
    };
  }, [file.id, base, text, dirty, room, together.cut]);

  const save = async (over = base) => {
    if (busy) return;
    setBusy(true);
    const send = async (from: number) => {
      const { text: sent, seq } = room ? await room.settle() : { text, seq: 0 };
      const body = new Blob([savedText({ text: sent, crlf: opened.crlf, bom: opened.bom })]);
      const now = await uploadFile(body, { name: file.name, replace: file.id, base: from });
      savedAs(now.current_version, sent);
      // Unsaid, the others only learn it later: the file itself is saved.
      await room?.saved(now.current_version, seq).catch(() => undefined);
      notify.saved(t("saved", { version: now.current_version }));
      await qc.invalidateQueries({ queryKey: fileKeys.all });
    };
    try {
      try {
        await send(over);
      } catch (e) {
        if (!room || !hasChanged(e)) throw e;
        saidHere(e);
        // Somebody of the room saved at the same moment: what they saved is in this text already.
        await new Promise((done) => setTimeout(done, 1_000));
        if (room.version <= over) throw e;
        await send(room.version);
      }
    } catch (e) {
      if (hasChanged(e)) {
        saidHere(e);
        await qc.invalidateQueries({ queryKey: fileKeys.all });
        setChanged(true);
      } else notify.error(e);
    } finally {
      setBusy(false);
    }
  };

  const startAgain = async () => {
    const message = t(room ? "together.discardConfirm" : "discardConfirm");
    const confirmLabel = t(room ? "together.discard" : "discard");
    if (dirty && !(await confirmAction({ message, confirmLabel }))) return;
    forgetDraft(file.id);
    if (room) {
      // Everyone there opens the file again, this editor too.
      const now = await load(file.id, file.current_version);
      if (now) await startOver(file.id, now, room.room.id).catch(notify.error);
      return;
    }
    // Same version: nothing else would come back from the server.
    if (file.current_version === opened.version) {
      setText(opened.text);
      setSaved(opened.text);
      setBase(opened.version);
      setRestored(false);
      setChanged(false);
    } else await onReload(file.current_version);
  };

  const { line, column } = place(text, at);
  const status = busy ? "saving" : dirty ? "unsaved" : "upToDate";

  return (
    <form
      ref={form}
      // The panel scrolls as one page; the text scrolls by itself, its buttons always in sight.
      className="flex h-[calc(100dvh-220px)] min-h-[360px] flex-col gap-3"
      aria-label={t("title", { name: file.name })}
      onSubmit={(e) => {
        e.preventDefault();
        if (dirty) void save();
      }}
      onKeyDown={(e) => {
        if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "s") {
          e.preventDefault();
          if (dirty) void save();
        } else if (room && e.target === area.current && (e.ctrlKey || e.metaKey) && !e.altKey) {
          const key = e.key.toLowerCase();
          if (key !== "z" && key !== "y") return;
          e.preventDefault();
          if (key === "y" || e.shiftKey) room.redo();
          else room.undo();
        }
      }}
      onCompositionStart={() => room?.hold(true)}
      // The letter composed is written first, in some browsers after this.
      onCompositionEnd={() => setTimeout(() => room?.hold(false), 0)}
    >
      <div className="flex flex-wrap items-center gap-2">
        <Back onClose={onClose} />
        <h3 className="m-0 min-w-32 flex-1 truncate text-[15px] font-semibold" dir="auto">
          {file.name}
        </h3>
        {kind === "markdown" && (
          <SegmentedControl
            data-views
            size="xs"
            value={show}
            onChange={(v) => setShow(v as Show)}
            aria-label={t("show.label")}
            data={(["write", "both", "result"] as const).map((v) => ({ value: v, label: t(`show.${v}`) }))}
          />
        )}
        <DisabledReason reason={dirty ? null : tc("nothingChanged")}>
          <Button
            type="submit"
            size="compact-sm"
            loading={busy}
            disabled={!dirty}
            leftSection={<IconDeviceFloppy size={14} aria-hidden="true" />}
          >
            {t("save")}
          </Button>
        </DisabledReason>
      </div>

      {writers.length > 0 && (
        <p role="status" className="m-0 flex min-w-0 items-center gap-1.5 px-1 text-xs text-muted">
          <IconUsers size={14} className="shrink-0" aria-hidden="true" />
          <span className="min-w-0 truncate">
            {t("together.with", {
              count: namesOf(writers).length,
              names: format.list(namesOf(writers), { type: "conjunction" }),
            })}
          </span>
        </p>
      )}
      {together.cut && <Notice tone="warn">{t("together.cut")}</Notice>}

      {changed ? (
        <Alert color="yellow" title={t("changedTitle")}>
          <div className="flex flex-col items-start gap-2 text-sm">
            {t("changedText")}
            <div className="flex flex-wrap gap-2">
              <Explained info={tips("file.takeTheirs")}>
                <Button size="compact-sm" variant="default" onClick={() => void startAgain()}>
                  {t("takeTheirs")}
                </Button>
              </Explained>
              <Explained info={tips("file.saveMine")}>
                <Button
                  size="compact-sm"
                  variant="default"
                  loading={busy}
                  onClick={() => void save(file.current_version)}
                >
                  {t("saveMine")}
                </Button>
              </Explained>
            </div>
          </div>
        </Alert>
      ) : (
        (restored || (found && dirty && writers.length === 0)) && (
          <Alert color="accent">
            <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
              {t(restored ? "restored" : "together.found")}
              <Button size="compact-sm" variant="default" onClick={() => void startAgain()}>
                {t(restored ? "discard" : "together.discard")}
              </Button>
            </div>
          </Alert>
        )
      )}

      <div
        className={`grid min-h-0 flex-1 overflow-hidden rounded-2xl border border-line ${
          kind === "markdown" && show === "both" ? "grid-rows-2 md:grid-cols-2 md:grid-rows-1" : ""
        }`}
      >
        {(kind !== "markdown" || show !== "result") && (
          <CodeArea
            area={area}
            text={text}
            onChange={change}
            kind={kind}
            lang={lang}
            label={t("title", { name: file.name })}
            describedBy={hint}
            onPlace={(place) => {
              setAt(place);
              room?.moved(place);
            }}
            offered={isNote ? offered : undefined}
            readOnly={together.state === "entering"}
            marks={marks}
          />
        )}
        {kind === "markdown" && show !== "write" && (
          <section
            aria-label={t("show.result")}
            className="min-h-0 overflow-auto border-line bg-bg p-4 max-md:border-t md:border-s"
          >
            {result.trim() ? (
              <Notes.Provider value={names}>
                <Markdown source={result} />
              </Notes.Provider>
            ) : (
              <Empty>{t("nothingYet")}</Empty>
            )}
          </section>
        )}
        {isNote && show !== "result" && (
          <NamePicker file={file} area={area} text={text} at={at} onChange={change} onOffered={setOffered} />
        )}
      </div>

      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 px-1 text-xs text-muted">
        <span role="status">{t(`status.${status}`)}</span>
        <span id={hint}>
          {kind === "text" ? t("hintText") : t("hint")} {isNote && t("hintNote")}
        </span>
        <span className="tabular-nums">
          {t("place", { line: format.number(line), column: format.number(column) })}
        </span>
      </div>
    </form>
  );
}
