"use client";

import type { Schemas } from "@bragnan/sdk";
import { ActionIcon, Button, Switch, Textarea, TextInput, Tooltip } from "@mantine/core";
import {
  IconDownload,
  IconFileText,
  IconListDetails,
  IconPencil,
  IconTrash,
  IconUpload,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useAddNote,
  useForgetSource,
  useMe,
  useShareSource,
  useSourceChunks,
  useSources,
  useUploadSource,
} from "@/lib/api";
import { useOffered } from "@/lib/access";
import { useSure } from "@/lib/useSure";
import { GiveFile } from "../../files/ChooseFile";
import { DisabledReason, InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, Empty, useNotify, ListSkeleton } from "../ui";
import { Select } from "../../Select";
import { KeptFolders } from "./KeptFolders";
import { NotRead, PagesSeen } from "./reading";

type Source = Schemas["Source"];
/** Photos and scans, read by a model that sees pictures (ADR-0160). */
const PICTURES = ".png,.jpg,.jpeg,.webp,image/png,image/jpeg,image/webp";
/** What can be read: text, Markdown, web pages, emails, PDF, Word, Excel and PowerPoint; photos too, where
 *  the instance reads scans. */
export function useAccept(): string {
  return useOffered("read_scans") ? `${ACCEPT},${PICTURES}` : ACCEPT;
}
const ACCEPT =
  ".txt,.md,.markdown,.html,.htm,.eml,.pdf,.csv,.log,.docx,.xlsx,.pptx,text/plain,text/markdown,text/html,message/rfc822,application/pdf," +
  "application/vnd.openxmlformats-officedocument.wordprocessingml.document," +
  "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet," +
  "application/vnd.openxmlformats-officedocument.presentationml.presentation";
export const MAX_BYTES = 25 * 1024 * 1024;

/** Shared spaces the person can add to (not as a viewer). */
function useShareableSpaces() {
  const { data: me } = useMe();
  return (me?.workspaces ?? []).filter((w) => w.kind !== "personal" && w.role !== "viewer");
}

function statusColor(s: string) {
  return s === "indexed" ? "accent" : s === "failed" ? "red" : "yellow";
}

/** Documents and notes the agent can search and cite (M-003). */
export function Documents() {
  const t = useTranslations("memory");
  const sources = useSources();
  const upload = useUploadSource();
  const notify = useNotify();
  const [writing, setWriting] = useState(false);
  const accept = useAccept();
  const scans = useOffered("read_scans");
  return (
    <div className="flex flex-col gap-4">
      <KeptFolders />
      <Card
        id="documents-title"
        title={t("documents.title")}
        intro={scans ? `${t("documents.intro")} ${t("documents.introScans")}` : t("documents.intro")}
        actions={
          <>
            <Button
              size="compact-sm"
              variant="default"
              leftSection={<IconPencil size={14} aria-hidden="true" />}
              onClick={() => setWriting(true)}
            >
              {t("notes.title")}
            </Button>
            <GiveFile
              accept={accept}
              onChange={(file) => {
                if (!file) return;
                if (file.size > MAX_BYTES) {
                  notify.error(new Error(t("documents.tooLarge")));
                  return;
                }
                upload.mutate(file, {
                  onError: notify.error,
                  onSuccess: (r) => notify.saved(r.queued ? t("documents.queued") : t("documents.unchanged")),
                });
              }}
            >
              {(props) => (
                <Button
                  {...props}
                  size="compact-sm"
                  leftSection={<IconUpload size={14} />}
                  loading={upload.isPending}
                >
                  {t("documents.upload")}
                </Button>
              )}
            </GiveFile>
          </>
        }
      >
        {!sources.data ? (
          <ListSkeleton />
        ) : sources.data.length === 0 ? (
          <Empty>{t("documents.none")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0">
            {sources.data.map((s) => (
              <SourceRow key={s.id} source={s} />
            ))}
          </ul>
        )}
      </Card>
      <FormModal opened={writing} onClose={() => setWriting(false)} title={t("notes.title")}>
        <AddNote onDone={() => setWriting(false)} />
      </FormModal>
    </div>
  );
}

function SourceRow({ source: s }: { source: Source }) {
  const t = useTranslations("memory");
  const format = useFormatter();
  const sure = useSure();
  const forget = useForgetSource();
  const share = useShareSource();
  const notify = useNotify();
  const [open, setOpen] = useState(false);
  const [sharing, setSharing] = useState(false);
  const chunks = useSourceChunks(open ? s.id : null);
  const spaces = useShareableSpaces();
  const { data: me } = useMe();
  const space = me?.workspaces.find((w) => w.id === s.workspace_id);

  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="flex flex-wrap items-center gap-3">
        <IconFileText size={18} className="shrink-0 text-muted" aria-hidden="true" />
        <div className="min-w-[10rem] flex-1">
          <p className="m-0 truncate text-sm font-medium">{s.title}</p>
          <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-muted">
            <InfoBadge
              info={t(`documents.statusesInfo.${s.status}`)}
              size="xs"
              variant="light"
              color={statusColor(s.status)}
            >
              {t(`documents.statuses.${s.status}`)}
            </InfoBadge>
            <span>{format.number(s.bytes / 1024, { maximumFractionDigits: 0 })} KB</span>
            {s.status === "indexed" && (
              <>
                <span aria-hidden="true">·</span>
                <span>{t("documents.passages", { count: s.chunks })}</span>
              </>
            )}
            {s.version > 1 && <span>· {t("memories.version", { n: s.version })}</span>}
            {s.shared && space && (
              <InfoBadge
                info={t(s.owned ? "documents.sharedInfo" : "documents.sharedByInfo", {
                  space: space.name,
                  name: s.owner_name ?? "",
                })}
                size="xs"
                variant="outline"
                color="gray"
              >
                {t("documents.sharedIn", { space: space.name })}
              </InfoBadge>
            )}
            <PagesSeen source={s} />
            <span aria-hidden="true">·</span>
            <span>{format.dateTime(new Date(s.created_at), { dateStyle: "medium" })}</span>
          </div>
          <NotRead source={s} />
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {s.owned && (
            <DisabledReason reason={!s.shared && spaces.length === 0 ? t("documents.noSpace") : null}>
              <Switch
                size="xs"
                color="accent"
                label={t("documents.share")}
                checked={s.shared}
                disabled={!s.shared && spaces.length === 0}
                onChange={(e) => {
                  if (e.currentTarget.checked) setSharing(true);
                  else share.mutate({ id: s.id, shared: false }, { onError: notify.error });
                }}
              />
            </DisabledReason>
          )}
          <DisabledReason reason={s.status === "indexed" ? null : t(`documents.statusesInfo.${s.status}`)}>
            <ActionIcon
              variant={open ? "light" : "subtle"}
              color={open ? "accent" : "gray"}
              aria-label={t("documents.passagesButton")}
              aria-expanded={open}
              disabled={s.status !== "indexed"}
              onClick={() => setOpen(!open)}
            >
              <IconListDetails size={16} />
            </ActionIcon>
          </DisabledReason>
          <Tooltip label={t("documents.download")}>
            <ActionIcon
              component="a"
              href={`/api/v1/memory/sources/${s.id}/original`}
              variant="subtle"
              color="gray"
              aria-label={t("documents.download")}
            >
              <IconDownload size={16} />
            </ActionIcon>
          </Tooltip>
          {s.owned && (
            <Tooltip label={t("actions.forget")}>
              <ActionIcon
                variant="subtle"
                color="red"
                aria-label={t("actions.forget")}
                loading={forget.isPending}
                onClick={() =>
                  void sure("document", { title: s.title }, () =>
                    forget.mutate(s.id, { onError: notify.error }),
                  )
                }
              >
                <IconTrash size={16} />
              </ActionIcon>
            </Tooltip>
          )}
        </div>
      </div>
      <FormModal opened={sharing} onClose={() => setSharing(false)} title={t("documents.shareTitle")}>
        <ShareForm source={s} onDone={() => setSharing(false)} />
      </FormModal>
      {open && (
        <div className="flex max-h-72 flex-col gap-2 overflow-y-auto border-t border-line pt-3">
          {!chunks.data ? (
            <ListSkeleton />
          ) : (
            chunks.data.map((c) => (
              <div key={c.id} className="rounded-lg bg-bg px-3 py-2 text-xs">
                {c.heading && <p className="m-0 mb-1 font-semibold">{c.heading}</p>}
                <p className="m-0 whitespace-pre-wrap">{c.content}</p>
              </div>
            ))
          )}
        </div>
      )}
    </li>
  );
}

function AddNote({ onDone }: { onDone: () => void }) {
  const t = useTranslations("memory");
  const add = useAddNote();
  const notify = useNotify();
  const [title, setTitle] = useState("");
  const [text, setText] = useState("");
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-sm text-muted">{t("notes.intro")}</p>
      <form
        className="flex flex-col gap-3"
        aria-label={t("notes.title")}
        onSubmit={(e) => {
          e.preventDefault();
          add.mutate(
            { title: title.trim() || undefined, text },
            {
              onError: notify.error,
              onSuccess: () => {
                notify.saved(t("documents.queued"));
                onDone();
              },
            },
          );
        }}
      >
        <TextInput
          data-autofocus
          label={t("notes.name")}
          value={title}
          onChange={(e) => setTitle(e.currentTarget.value)}
        />
        <Textarea
          autosize
          minRows={6}
          maxRows={16}
          label={t("notes.text")}
          value={text}
          onChange={(e) => setText(e.currentTarget.value)}
        />
        <FormActions onCancel={onDone}>
          <SubmitButton disabled={!text.trim()} loading={add.isPending}>
            {t("notes.save")}
          </SubmitButton>
        </FormActions>
      </form>
    </div>
  );
}

/** Shares a document with one of the person's shared spaces. */
function ShareForm({ source, onDone }: { source: Source; onDone: () => void }) {
  const t = useTranslations("memory");
  const share = useShareSource();
  const notify = useNotify();
  const spaces = useShareableSpaces();
  const [space, setSpace] = useState<string | null>(spaces.length === 1 ? spaces[0]!.id : null);
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("documents.shareTitle")}
      onSubmit={(e) => {
        e.preventDefault();
        if (!space) return;
        share.mutate(
          { id: source.id, shared: true, workspace_id: space },
          {
            onError: notify.error,
            onSuccess: () => {
              notify.saved(
                t("documents.sharedDone", { space: spaces.find((w) => w.id === space)?.name ?? "" }),
              );
              onDone();
            },
          },
        );
      }}
    >
      <p className="m-0 text-sm text-muted">{t("documents.shareIntro", { title: source.title })}</p>
      <Select
        data-autofocus
        label={t("documents.shareWith")}
        data={spaces.map((w) => ({ value: w.id, label: w.name }))}
        value={space}
        onChange={setSpace}
        allowDeselect={false}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!space} loading={share.isPending}>
          {t("documents.shareButton")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
