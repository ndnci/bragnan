"use client";

import { ActionIcon, Button, FileButton, NumberInput, TagsInput, TextInput, Tooltip } from "@mantine/core";
import {
  IconArrowLeft,
  IconDownload,
  IconLink,
  IconLinkOff,
  IconMessageCirclePlus,
  IconNotes,
  IconPencil,
  IconRestore,
  IconTrash,
  IconUpload,
} from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useFormatter, useNow, useTranslations } from "next-intl";
import { useContext, useEffect, useMemo, useRef, useState, type RefObject } from "react";
import { Notes } from "@/components/answer/notes";
import { confirmAction } from "@/components/Confirm";
import { Notice } from "@/components/Notice";
import {
  fileContentUrl,
  fileKeys,
  uploadFile,
  useCreateFileLink,
  useDeleteFileVersion,
  useFile,
  useFileLinks,
  useFileVersions,
  useFolders,
  useGoneFile,
  useRestoreFileVersion,
  useRevokeFileLink,
  useTrashFile,
  useUpdateFile,
  type FileEntry,
} from "@/lib/api";
import { useOffered } from "@/lib/access";
import { fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { DisabledReason, InfoBadge, SubmitButton, Explained } from "../../Explain";
import { GoneFile } from "../../answer/GoneFile";
import { CopyLine } from "../../CopyLine";
import { KeptForm, useUnsaved } from "../../KeptForm";
import { FormActions, FormModal } from "../../FormModal";
import { Markdown } from "../../Markdown";
import { Card, Empty, PanelSkeleton, useNotify, ListSkeleton } from "../ui";
import { Comments } from "./Comments";
import { canEditText, FileEditor, useWhyNotEditable } from "./FileEditor";
import { folderPaths, formatBytes, officeKind, previewKind } from "./format";
import { LinkedNotes, useNoteNames } from "./LinkedNotes";
import { OfficePreview } from "./OfficePreview";
import { selectedIn, showQuote } from "./quotes";
import { SceneView } from "../../scene/SceneView";
import { FileBadges, FileIcon } from "./Rows";
import { Select } from "../../Select";

/** One file: preview, name, folder and tags, versions and share links. */
export function FileDetails({
  id,
  editing,
  onEdit,
  onClose,
  onOpenFolder,
}: {
  id: string;
  /** Its text is open to be changed. */
  editing: boolean;
  onEdit: (on: boolean) => void;
  onClose: () => void;
  onOpenFolder: (folder: string | null) => void;
}) {
  const t = useTranslations("files");
  const file = useFile(id);
  const gone = useGoneFile(file.isError ? id : undefined);
  if (file.isError) {
    return (
      <div className="flex flex-col gap-4">
        <Back onClose={onClose} />
        <Empty>{gone.data ? <GoneFile id={id} name={gone.data.name} /> : t("missing")}</Empty>
      </div>
    );
  }
  if (!file.data) return <PanelSkeleton />;
  const f = file.data;
  if (editing) return <FileEditor file={f} onClose={() => onEdit(false)} />;
  return (
    <div className="flex flex-col gap-4">
      <Back onClose={onClose} />
      <Content key={f.id} file={f} onOpenFolder={onOpenFolder} onEdit={() => onEdit(true)} />
      <Versions file={f} />
      {f.can_edit && f.scan_status !== "infected" && !f.deleted_at && <Links file={f} />}
    </div>
  );
}

/** What the file holds, and what goes with it: its details, the notes around it, its comments. */
function Content({
  file: f,
  onOpenFolder,
  onEdit,
}: {
  file: FileEntry;
  onOpenFolder: (folder: string | null) => void;
  onEdit: () => void;
}) {
  const offered = useOffered("linked_notes") && f.scan_status !== "infected";
  const names = useNoteNames(f);
  const shown = useRef<HTMLElement>(null);
  const writing = useRef<HTMLTextAreaElement>(null);
  const [quote, setQuote] = useState<string | null>(null);
  return (
    <>
      <Notes.Provider value={names}>
        <Preview
          file={f}
          shown={shown}
          onQuote={
            offered && f.can_edit && !f.deleted_at
              ? (words) => {
                  setQuote(words);
                  writing.current?.focus();
                }
              : undefined
          }
        />
      </Notes.Provider>
      <KeptForm key={f.id} value={f} version={f.updated_at}>
        {(file) => <Details file={file} onOpenFolder={onOpenFolder} onEdit={onEdit} />}
      </KeptForm>
      {names && <LinkedNotes file={f} names={names} />}
      {offered && (
        <Comments
          file={f}
          quote={quote}
          onQuote={setQuote}
          onShow={(words) => showQuote(shown.current, words)}
          area={writing}
        />
      )}
    </>
  );
}

function Back({ onClose }: { onClose: () => void }) {
  const t = useTranslations("files");
  return (
    <div>
      <Button
        size="compact-sm"
        variant="subtle"
        color="gray"
        leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
        onClick={onClose}
      >
        {t("back")}
      </Button>
    </div>
  );
}

/** The words selected in what is shown, and where to put the button that comments them. */
function useSelected(shown: RefObject<HTMLElement | null>, on: boolean) {
  const [selected, setSelected] = useState<{ words: string; top: number; left: number } | null>(null);
  useEffect(() => {
    if (!on) return;
    const look = () => {
      const now = selectedIn(shown.current);
      const around = shown.current?.getBoundingClientRect();
      if (!now || !around) return setSelected(null);
      const { words, box } = now;
      // Under the words, never out of what is shown.
      const top = Math.min(Math.max(box.bottom - around.top + 6, 8), around.height - 36);
      const left = Math.min(Math.max(box.left + box.width / 2 - around.left, 70), around.width - 70);
      setSelected({ words, top, left });
    };
    document.addEventListener("selectionchange", look);
    // What is shown scrolls by itself: the button stays with the words.
    const box = shown.current;
    box?.addEventListener("scroll", look, true);
    return () => {
      document.removeEventListener("selectionchange", look);
      box?.removeEventListener("scroll", look, true);
    };
  }, [shown, on]);
  return on ? selected : null;
}

function Preview({
  file: f,
  shown,
  onQuote,
}: {
  file: FileEntry;
  shown: RefObject<HTMLElement | null>;
  /** Comments some words of it; undefined for whoever only reads. */
  onQuote?: (words: string) => void;
}) {
  const t = useTranslations("files");
  const note = useContext(Notes) !== null;
  const selected = useSelected(shown, !!onQuote);
  const kind = f.scan_status === "infected" ? null : previewKind(f.mime, f.name);
  const src = fileContentUrl(f.id, { version: f.current_version });
  const [text, setText] = useState<string | null>(null);
  useEffect(() => {
    if (kind !== "text") return;
    const ctl = new AbortController();
    fetch(src, { credentials: "include", signal: ctl.signal })
      .then((r) => (r.ok ? r.text() : Promise.reject(new Error(String(r.status)))))
      .then((body) => setText(body.slice(0, note ? 200_000 : 20_000)))
      .catch(() => setText(null));
    return () => ctl.abort();
  }, [kind, src, note]);

  return (
    <section
      ref={shown}
      className="relative flex min-h-[120px] items-center justify-center overflow-hidden rounded-2xl border border-line bg-surface"
      aria-label={t("preview")}
    >
      {f.scan_status === "infected" ? (
        <Notice className="m-6">{t("scan.quarantined", { detail: f.scan_detail ?? "" })}</Notice>
      ) : kind === "image" ? (
        // eslint-disable-next-line @next/next/no-img-element -- served by the API, not optimizable
        <img src={src} alt={f.name} className="max-h-[420px] max-w-full object-contain" />
      ) : kind === "video" ? (
        <video src={src} controls className="max-h-[420px] w-full" aria-label={f.name} />
      ) : kind === "audio" ? (
        <audio src={src} controls className="w-full p-4" aria-label={f.name} />
      ) : kind === "scene" ? (
        <div className="w-full p-3">
          <SceneView file={f.id} version={f.current_version} label={f.name} />
        </div>
      ) : kind === "pdf" ? (
        <iframe src={src} title={f.name} className="h-[480px] w-full border-0" />
      ) : kind === "office" ? (
        <OfficePreview src={src} name={f.name} kind={officeKind(f.mime)!} />
      ) : kind === "text" && note ? (
        <div className="max-h-[560px] w-full self-start overflow-auto p-4 text-sm">
          {text === null ? "…" : text.trim() ? <Markdown source={text} /> : t("linked.nothingYet")}
        </div>
      ) : kind === "text" ? (
        <pre
          className="m-0 max-h-[420px] w-full self-start overflow-auto p-4 text-xs whitespace-pre-wrap"
          dir="auto"
        >
          {text ?? "…"}
        </pre>
      ) : (
        <div className="flex flex-col items-center gap-2 p-6 text-muted">
          <FileIcon mime={f.mime} size={36} />
          <span className="text-xs">{t("noPreview")}</span>
        </div>
      )}
      {selected && onQuote && (
        <Button
          size="compact-xs"
          className="!absolute -translate-x-1/2 shadow-md"
          style={{ top: selected.top, left: selected.left }}
          leftSection={<IconMessageCirclePlus size={13} aria-hidden="true" />}
          // Pressing it must not lose what is selected.
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => onQuote(selected.words)}
        >
          {t("comments.these")}
        </Button>
      )}
    </section>
  );
}

function Details({
  file: f,
  onOpenFolder,
  onEdit,
}: {
  file: FileEntry;
  onOpenFolder: (folder: string | null) => void;
  onEdit: () => void;
}) {
  const t = useTranslations("files");
  const format = useFormatter();
  const notify = useNotify();
  const update = useUpdateFile();
  const toTrash = useTrashFile();
  const folders = useFolders(f.workspace_id);
  const tooLarge = useWhyNotEditable(f);
  const [name, setName] = useState(f.name);
  const [tags, setTags] = useState<string[]>(f.tags);
  const [folder, setFolder] = useState<string>(f.folder_id ?? "");
  const tc = useTranslations();
  const errors = fieldErrors(update.error, tc);

  // Full paths ("Docs / Inner") for the folder picker.
  const options = useMemo(
    () => [{ value: "", label: t("root") }, ...folderPaths(folders.data ?? [])],
    [folders.data, t],
  );

  const dirty =
    name.trim() !== f.name || folder !== (f.folder_id ?? "") || tags.join("\u0000") !== f.tags.join("\u0000");
  useUnsaved(dirty && !update.isPending && !update.isSuccess);
  const from = f.provenance as { source?: string; model?: string; service?: string } | null;
  const source = from?.source ?? "upload";
  const created = source === "created";

  return (
    <Card
      id="file-details"
      title={f.name}
      intro={`${formatBytes(f.size)} · ${f.mime}`}
      actions={
        <>
          <FileBadges file={f} />
          {canEditText(f) && (
            <DisabledReason reason={tooLarge}>
              <Button
                size="compact-sm"
                disabled={!!tooLarge}
                leftSection={<IconPencil size={14} aria-hidden="true" />}
                onClick={onEdit}
              >
                {t("editor.edit")}
              </Button>
            </DisabledReason>
          )}
          <MakeNotes file={f} />
          {f.scan_status !== "infected" && (
            <Button
              component="a"
              href={fileContentUrl(f.id, { download: true })}
              download
              size="compact-sm"
              variant="default"
              leftSection={<IconDownload size={14} aria-hidden="true" />}
            >
              {t("download")}
            </Button>
          )}
        </>
      }
    >
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          update.mutate(
            { id: f.id, name: name.trim(), tags, folder_id: folder || null },
            { onSuccess: () => notify.saved(), onError: notify.error },
          );
        }}
      >
        {!f.can_edit && <p className="m-0 text-xs text-muted">{t("readOnly")}</p>}
        <TextInput
          label={t("fields.name")}
          value={name}
          onChange={(e) => setName(e.currentTarget.value)}
          disabled={!f.can_edit}
          data-reason-shown
          error={errors.name}
        />
        <div className="grid gap-3 sm:grid-cols-2">
          <Select
            label={t("fields.folder")}
            data={options}
            value={folder}
            onChange={(v) => setFolder(v ?? "")}
            disabled={!f.can_edit}
            data-reason-shown
            allowDeselect={false}
          />
          <TagsInput
            label={t("fields.tags")}
            value={tags}
            onChange={setTags}
            disabled={!f.can_edit}
            data-reason-shown
            maxTags={20}
            error={errors.tags}
          />
        </div>
        <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-xs text-muted">
          <dt>{t("fields.source")}</dt>
          <dd className="m-0">{t(`sources.${source === "agent" || created ? "agent" : "upload"}`)}</dd>
          {created && from?.model && (
            <>
              <dt>{t("fields.madeWith")}</dt>
              <dd className="m-0 [overflow-wrap:anywhere]">
                {[from.model, from.service].filter(Boolean).join(" · ")}
              </dd>
            </>
          )}
          <dt>{t("fields.created")}</dt>
          <dd className="m-0">
            {format.dateTime(new Date(f.created_at), { dateStyle: "medium", timeStyle: "short" })}
          </dd>
          <dt>{t("fields.modified")}</dt>
          <dd className="m-0">
            {format.dateTime(new Date(f.updated_at), { dateStyle: "medium", timeStyle: "short" })}
          </dd>
          <dt>{t("fields.checksum")}</dt>
          <dd className="m-0 truncate font-mono" title={f.sha256}>
            {f.sha256.slice(0, 16)}…
          </dd>
        </dl>
        {f.can_edit && (
          <div className="flex flex-wrap items-center justify-between gap-2">
            <Button
              size="compact-sm"
              variant="subtle"
              color="red"
              leftSection={<IconTrash size={14} aria-hidden="true" />}
              loading={toTrash.isPending}
              onClick={() =>
                toTrash.mutate(f.id, {
                  onSuccess: () => {
                    notify.saved(t("trashed"));
                    onOpenFolder(f.folder_id ?? null);
                  },
                  onError: notify.error,
                })
              }
            >
              {t("trash")}
            </Button>
            <SubmitButton
              size="compact-sm"
              disabled={!dirty}
              reason={tc("common.nothingChanged")}
              loading={update.isPending}
            >
              {t("save")}
            </SubmitButton>
          </div>
        )}
      </form>
    </Card>
  );
}

/** Begins a request about a recording, for the person to complete and send (ADR-0167). */
function MakeNotes({ file: f }: { file: FileEntry }) {
  const tips = useTranslations("tips");
  const t = useTranslations("files.notes");
  const offered = useOffered("recordings");
  const draftRequest = useUi((s) => s.draftRequest);
  const kind = previewKind(f.mime, f.name);
  const heard = kind === "audio" || kind === "video";
  if (!offered || !heard || f.deleted_at || f.scan_status === "infected") return null;
  return (
    <Explained info={tips("file.makeNotes")}>
      <Button
        size="compact-sm"
        variant="default"
        leftSection={<IconNotes size={14} aria-hidden="true" />}
        onClick={() => draftRequest(t("request", { name: f.name }))}
      >
        {t("make")}
      </Button>
    </Explained>
  );
}

function Versions({ file: f }: { file: FileEntry }) {
  const t = useTranslations("files");
  const format = useFormatter();
  const notify = useNotify();
  const qc = useQueryClient();
  const versions = useFileVersions(f.id);
  const sure = useSure();
  const restore = useRestoreFileVersion();
  const remove = useDeleteFileVersion();
  const [progress, setProgress] = useState<number | null>(null);

  return (
    <Card
      id="file-versions"
      title={t("versions.title")}
      intro={t("versions.intro")}
      actions={
        f.can_edit &&
        !f.deleted_at && (
          <FileButton
            onChange={async (file) => {
              if (!file) return;
              setProgress(0);
              try {
                await uploadFile(file, { name: file.name, replace: f.id }, setProgress);
                notify.saved(t("versions.uploaded"));
              } catch (e) {
                notify.error(e);
              } finally {
                setProgress(null);
                await qc.invalidateQueries({ queryKey: fileKeys.all });
              }
            }}
          >
            {(props) => (
              <Button
                {...props}
                size="compact-sm"
                variant="default"
                leftSection={<IconUpload size={14} aria-hidden="true" />}
                loading={progress !== null}
              >
                {t("versions.upload")}
              </Button>
            )}
          </FileButton>
        )
      }
    >
      {!versions.data ? (
        <ListSkeleton />
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("versions.title")}>
          {versions.data.map((v) => {
            const current = v.version === f.current_version;
            return (
              <li
                key={v.id}
                className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2"
              >
                <span className="words text-sm">
                  {t("versions.number", { n: v.version })}
                  <span className="ms-2 text-xs text-muted">
                    {format.dateTime(new Date(v.created_at), { dateStyle: "medium", timeStyle: "short" })} ·{" "}
                    {formatBytes(v.size)}
                  </span>
                </span>
                {current && (
                  <InfoBadge info={t("versions.currentInfo")} size="xs" variant="light" color="accent">
                    {t("versions.current")}
                  </InfoBadge>
                )}
                <div className="flex items-center gap-1">
                  {f.scan_status !== "infected" && (
                    <Tooltip label={t("download")}>
                      <ActionIcon
                        component="a"
                        href={fileContentUrl(f.id, { version: v.version, download: true })}
                        download
                        variant="subtle"
                        color="gray"
                        aria-label={t("versions.downloadNamed", { n: v.version })}
                        data-does={t("download")}
                      >
                        <IconDownload size={16} aria-hidden="true" />
                      </ActionIcon>
                    </Tooltip>
                  )}
                  {f.can_edit && !current && !f.deleted_at && (
                    <>
                      <Tooltip label={t("versions.restore")}>
                        <ActionIcon
                          variant="subtle"
                          color="gray"
                          aria-label={t("versions.restoreNamed", { n: v.version })}
                          data-does={t("versions.restore")}
                          loading={restore.isPending}
                          onClick={() =>
                            void sure("fileVersion", { n: String(v.version) }, () =>
                              restore.mutate({ id: f.id, version: v.version }, { onError: notify.error }),
                            )
                          }
                        >
                          <IconRestore size={16} aria-hidden="true" />
                        </ActionIcon>
                      </Tooltip>
                      <Tooltip label={t("versions.delete")}>
                        <ActionIcon
                          variant="subtle"
                          color="gray"
                          aria-label={t("versions.deleteNamed", { n: v.version })}
                          data-does={t("versions.delete")}
                          loading={remove.isPending}
                          onClick={async () => {
                            const asked = {
                              message: t("versions.deleteConfirm", { n: v.version }),
                              confirmLabel: t("versions.delete"),
                            };
                            if (await confirmAction(asked)) {
                              remove.mutate({ id: f.id, version: v.version }, { onError: notify.error });
                            }
                          }}
                        >
                          <IconTrash size={16} aria-hidden="true" />
                        </ActionIcon>
                      </Tooltip>
                    </>
                  )}
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </Card>
  );
}

const EXPIRY = [1, 24, 24 * 7, 24 * 30, 24 * 90];

function Links({ file: f }: { file: FileEntry }) {
  const t = useTranslations("files");
  const format = useFormatter();
  const notify = useNotify();
  const links = useFileLinks(f.id);
  const sure = useSure();
  const revoke = useRevokeFileLink();
  const [adding, setAdding] = useState(false);
  const [created, setCreated] = useState<string | null>(null);
  const now = useNow({ updateInterval: 60_000 }).getTime();

  return (
    <Card
      id="file-links"
      title={t("links.title")}
      intro={t("links.intro")}
      actions={
        <Button
          size="xs"
          leftSection={<IconLink size={14} aria-hidden="true" />}
          onClick={() => {
            setCreated(null);
            setAdding(true);
          }}
        >
          {t("links.create")}
        </Button>
      }
    >
      {links.data && links.data.length === 0 ? (
        <Empty>{t("links.empty")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("links.title")}>
          {(links.data ?? []).map((l) => {
            const expired = new Date(l.expires_at).getTime() <= now;
            const used = l.max_downloads != null && l.downloads >= l.max_downloads;
            const state = l.revoked_at ? "revoked" : expired ? "expired" : used ? "used" : "active";
            return (
              <li
                key={l.id}
                className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2"
              >
                <span className="words text-xs text-muted">
                  {t("links.summary", {
                    created: format.dateTime(new Date(l.created_at), { dateStyle: "medium" }),
                    expires: format.dateTime(new Date(l.expires_at), {
                      dateStyle: "medium",
                      timeStyle: "short",
                    }),
                    downloads: l.downloads,
                    max: l.max_downloads ?? 0,
                  })}
                </span>
                <InfoBadge
                  info={t(`links.statesInfo.${state}`)}
                  size="xs"
                  variant="light"
                  color={state === "active" ? "accent" : "gray"}
                >
                  {t(`links.states.${state}`)}
                </InfoBadge>
                {state === "active" && (
                  <Tooltip label={t("links.revoke")}>
                    <ActionIcon
                      variant="subtle"
                      color="gray"
                      aria-label={t("links.revoke")}
                      loading={revoke.isPending}
                      onClick={() =>
                        void sure("fileLink", {}, () => revoke.mutate(l.id, { onError: notify.error }))
                      }
                    >
                      <IconLinkOff size={16} aria-hidden="true" />
                    </ActionIcon>
                  </Tooltip>
                )}
              </li>
            );
          })}
        </ul>
      )}
      <FormModal
        opened={adding}
        onClose={() => setAdding(false)}
        title={t("links.create")}
        guarded={created !== null}
      >
        {created ? (
          <CreatedLink url={created} onDone={() => setAdding(false)} />
        ) : (
          <NewLink file={f.id} onCreated={setCreated} onCancel={() => setAdding(false)} />
        )}
      </FormModal>
    </Card>
  );
}

function NewLink({
  file,
  onCreated,
  onCancel,
}: {
  file: string;
  onCreated: (url: string) => void;
  onCancel: () => void;
}) {
  const t = useTranslations("files");
  const notify = useNotify();
  const create = useCreateFileLink();
  const [hours, setHours] = useState("168");
  const [max, setMax] = useState<number | string>("");
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("links.create")}
      onSubmit={(e) => {
        e.preventDefault();
        create.mutate(
          {
            id: file,
            expires_in_hours: Number(hours),
            max_downloads: typeof max === "number" ? max : null,
          },
          {
            onSuccess: (c) => onCreated(`${window.location.origin}/api/v1/share/${c.token}`),
            onError: notify.error,
          },
        );
      }}
    >
      <div className="grid gap-3 sm:grid-cols-2">
        <Select
          label={t("links.expires")}
          data={EXPIRY.map((h) => ({ value: String(h), label: t("links.expiry", { hours: h }) }))}
          value={hours}
          onChange={(v) => setHours(v ?? "168")}
          allowDeselect={false}
        />
        <NumberInput
          label={t("links.maxDownloads")}
          placeholder={t("links.unlimited")}
          value={max}
          onChange={setMax}
          min={1}
          max={10000}
        />
      </div>
      <FormActions onCancel={onCancel}>
        <Button type="submit" loading={create.isPending}>
          {t("links.create")}
        </Button>
      </FormActions>
    </form>
  );
}

/** The new link, shown this one time. */
function CreatedLink({ url, onDone }: { url: string; onDone: () => void }) {
  const t = useTranslations("files");
  const tc = useTranslations("common");
  return (
    <div className="flex flex-col gap-3" role="status">
      <span className="text-sm text-muted">{t("links.once")}</span>
      <CopyLine text={url} label={t("links.url")} />
      <Button className="self-end" onClick={onDone}>
        {tc("done")}
      </Button>
    </div>
  );
}
