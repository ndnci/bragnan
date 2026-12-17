"use client";

import type { Schemas } from "@bragnan/sdk";
import { ActionIcon, Button, FileButton, Switch, Textarea, TextInput } from "@mantine/core";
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
  useShareSource,
  useSourceChunks,
  useSources,
  useUploadSource,
} from "@/lib/api";
import { DisabledReason, InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, Empty, useNotify, ListSkeleton } from "../ui";

type Source = Schemas["Source"];
const ACCEPT =
  ".txt,.md,.markdown,.html,.htm,.eml,.pdf,.csv,.log,text/plain,text/markdown,text/html,message/rfc822,application/pdf";
const MAX_BYTES = 25 * 1024 * 1024;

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
  return (
    <div className="flex flex-col gap-4">
      <Card
        id="documents-title"
        title={t("documents.title")}
        intro={t("documents.intro")}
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
            <FileButton
              accept={ACCEPT}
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
            </FileButton>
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
  const forget = useForgetSource();
  const share = useShareSource();
  const notify = useNotify();
  const [open, setOpen] = useState(false);
  const chunks = useSourceChunks(open ? s.id : null);

  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="flex items-center gap-3">
        <IconFileText size={18} className="shrink-0 text-muted" aria-hidden="true" />
        <div className="min-w-0 flex-1">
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
            <span aria-hidden="true">·</span>
            <span>{format.dateTime(new Date(s.created_at), { dateStyle: "medium" })}</span>
          </div>
          {s.error && <p className="m-0 mt-1 text-[11px] text-red-500">{s.error}</p>}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {s.owned && (
            <Switch
              size="xs"
              color="accent"
              label={t("documents.share")}
              checked={s.shared}
              onChange={(e) =>
                share.mutate({ id: s.id, shared: e.currentTarget.checked }, { onError: notify.error })
              }
            />
          )}
          <DisabledReason reason={s.status === "indexed" ? null : t(`documents.statusesInfo.${s.status}`)}>
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={t("documents.passagesButton")}
              aria-expanded={open}
              disabled={s.status !== "indexed"}
              onClick={() => setOpen(!open)}
            >
              <IconListDetails size={16} />
            </ActionIcon>
          </DisabledReason>
          <ActionIcon
            component="a"
            href={`/api/v1/memory/sources/${s.id}/original`}
            variant="subtle"
            color="gray"
            aria-label={t("documents.download")}
          >
            <IconDownload size={16} />
          </ActionIcon>
          {s.owned && (
            <ActionIcon
              variant="subtle"
              color="red"
              aria-label={t("actions.forget")}
              loading={forget.isPending}
              onClick={() => forget.mutate(s.id, { onError: notify.error })}
            >
              <IconTrash size={16} />
            </ActionIcon>
          )}
        </div>
      </div>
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
