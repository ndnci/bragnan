"use client";

import { discussions, MAX_COMMENT } from "@bragnan/client/notes";
import { ActionIcon, Button, Textarea, Tooltip } from "@mantine/core";
import {
  IconArrowBackUp,
  IconCheck,
  IconMessageCirclePlus,
  IconPencil,
  IconQuote,
  IconTrash,
  IconX,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useRef, useState, type RefObject } from "react";
import {
  useAddComment,
  useChangeComment,
  useDeleteComment,
  useFileComments,
  type FileComment,
  type FileEntry,
} from "@/lib/api";
import { useRelativeTime } from "@/lib/time";
import { useSure } from "@/lib/useSure";
import { DisabledReason, InfoBadge } from "../../Explain";
import { Card, Empty, ListSkeleton, useNotify } from "../ui";

/** What is written beside a file: on the whole, or on some words of it, with the answers under each (ADR-0218). */
export function Comments({
  file: f,
  quote,
  onQuote,
  onShow,
  area,
}: {
  file: FileEntry;
  /** The words of the file the next comment is about. */
  quote: string | null;
  onQuote: (quote: string | null) => void;
  /** Shows words in the file; false when they are not there any more. */
  onShow: (quote: string) => boolean;
  area: RefObject<HTMLTextAreaElement | null>;
}) {
  const t = useTranslations("files.comments");
  const comments = useFileComments(f.id, true);
  const [settledToo, setSettledToo] = useState(false);
  const { open, settled } = discussions(comments.data ?? []);
  const shown = settledToo ? [...open, ...settled] : open;
  return (
    <Card
      id="file-comments"
      title={t("title")}
      intro={t("intro")}
      actions={
        settled.length > 0 && (
          <Button
            size="compact-sm"
            variant="default"
            aria-pressed={settledToo}
            onClick={() => setSettledToo((on) => !on)}
          >
            {settledToo ? t("hideSettled") : t("showSettled", { count: settled.length })}
          </Button>
        )
      }
    >
      {!comments.data ? (
        <ListSkeleton />
      ) : shown.length === 0 ? (
        <Empty>{t("empty")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={t("title")}>
          {shown.map(([c, answers]) => (
            <Discussion key={c.id} file={f} comment={c} answers={answers} onShow={onShow} />
          ))}
        </ul>
      )}
      {f.can_edit && !f.deleted_at && (
        <Writing
          area={area}
          file={f}
          label={t("yours")}
          send={t("send")}
          quote={quote}
          onQuote={onQuote}
          onDone={() => onQuote(null)}
        />
      )}
    </Card>
  );
}

/** A comment or an answer being written. */
function Writing({
  file: f,
  label,
  send,
  parent,
  quote = null,
  onQuote,
  onDone,
  onCancel,
  area,
}: {
  file: FileEntry;
  label: string;
  send: string;
  parent?: string;
  quote?: string | null;
  onQuote?: (quote: string | null) => void;
  onDone: () => void;
  onCancel?: () => void;
  area?: RefObject<HTMLTextAreaElement | null>;
}) {
  const t = useTranslations("files.comments");
  const tc = useTranslations("common");
  const notify = useNotify();
  const add = useAddComment(f.id);
  const [body, setBody] = useState("");
  const words = body.trim();
  return (
    <form
      className="flex flex-col gap-2"
      aria-label={label}
      onSubmit={(e) => {
        e.preventDefault();
        if (!words || add.isPending) return;
        add.mutate(
          { body: words, quote, parent_id: parent },
          {
            onSuccess: () => {
              setBody("");
              onDone();
            },
            onError: notify.error,
          },
        );
      }}
    >
      {quote && (
        <div className="flex items-start gap-2 rounded-xl border border-line bg-surface px-3 py-2 text-xs">
          <IconQuote size={14} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
          <span className="line-clamp-3 min-w-0 flex-1" dir="auto">
            {quote}
          </span>
          <Tooltip label={t("noQuote")}>
            <ActionIcon
              size="sm"
              variant="subtle"
              color="gray"
              aria-label={t("noQuote")}
              onClick={() => onQuote?.(null)}
            >
              <IconX size={14} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        </div>
      )}
      <Textarea
        ref={area}
        label={label}
        value={body}
        onChange={(e) => setBody(e.currentTarget.value)}
        autosize
        minRows={2}
        maxRows={10}
        maxLength={MAX_COMMENT}
        dir="auto"
      />
      <div className="flex flex-wrap justify-end gap-2">
        {onCancel && (
          <Button size="compact-sm" variant="default" onClick={onCancel}>
            {tc("cancel")}
          </Button>
        )}
        <DisabledReason reason={words ? null : t("nothing")}>
          <Button
            type="submit"
            size="compact-sm"
            disabled={!words}
            loading={add.isPending}
            leftSection={<IconMessageCirclePlus size={14} aria-hidden="true" />}
          >
            {send}
          </Button>
        </DisabledReason>
      </div>
    </form>
  );
}

function Discussion({
  file: f,
  comment: c,
  answers,
  onShow,
}: {
  file: FileEntry;
  comment: FileComment;
  answers: FileComment[];
  onShow: (quote: string) => boolean;
}) {
  const t = useTranslations("files.comments");
  const format = useFormatter();
  const notify = useNotify();
  const change = useChangeComment(f.id);
  const [answering, setAnswering] = useState(false);
  const [gone, setGone] = useState(false);
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface p-3">
      {c.quote && (
        <button
          type="button"
          className="flex cursor-pointer items-start gap-2 border-0 border-s-2 border-solid border-accent bg-transparent py-0.5 ps-3 text-start text-xs text-muted hover:text-ink"
          title={t("showQuote")}
          onClick={() => setGone(!onShow(c.quote!))}
        >
          <span className="line-clamp-3" dir="auto">
            {c.quote}
          </span>
        </button>
      )}
      {gone && (
        <p role="status" className="m-0 text-xs text-muted">
          {t("quoteGone")}
        </p>
      )}
      <Words file={f} comment={c}>
        {c.resolved_at && (
          <InfoBadge
            className="shrink-0"
            size="xs"
            variant="light"
            color="green"
            info={t("settledInfo", {
              name: c.resolved_by ?? t("someone"),
              date: format.dateTime(new Date(c.resolved_at), { dateStyle: "medium" }),
            })}
          >
            {t("settled")}
          </InfoBadge>
        )}
      </Words>
      {answers.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-3 border-s border-line p-0 ps-3">
          {answers.map((a) => (
            <li key={a.id}>
              <Words file={f} comment={a} />
            </li>
          ))}
        </ul>
      )}
      {f.can_edit && !f.deleted_at && (
        <>
          {answering ? (
            <Writing
              file={f}
              label={t("yourAnswer")}
              send={t("answer")}
              parent={c.id}
              onDone={() => setAnswering(false)}
              onCancel={() => setAnswering(false)}
            />
          ) : (
            <div className="flex flex-wrap justify-end gap-2">
              <Button
                size="compact-xs"
                variant="default"
                leftSection={<IconArrowBackUp size={13} aria-hidden="true" />}
                onClick={() => setAnswering(true)}
              >
                {t("answer")}
              </Button>
              <Button
                size="compact-xs"
                variant="default"
                loading={change.isPending}
                leftSection={<IconCheck size={13} aria-hidden="true" />}
                onClick={() =>
                  change.mutate({ id: c.id, resolved: !c.resolved_at }, { onError: notify.error })
                }
              >
                {c.resolved_at ? t("reopen") : t("settle")}
              </Button>
            </div>
          )}
        </>
      )}
    </li>
  );
}

/** Who wrote what and when, and for one's own, how to change it. */
function Words({
  file: f,
  comment: c,
  children,
}: {
  file: FileEntry;
  comment: FileComment;
  /** A badge at the end of the line. */
  children?: React.ReactNode;
}) {
  const t = useTranslations("files.comments");
  const tc = useTranslations("common");
  const ago = useRelativeTime();
  const notify = useNotify();
  const sure = useSure();
  const change = useChangeComment(f.id);
  const remove = useDeleteComment(f.id);
  const [body, setBody] = useState<string | null>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const mine = c.mine && f.can_edit;
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <div className="flex items-start gap-2">
        <span className="min-w-0 flex-1 text-xs text-muted">
          <strong className="font-semibold text-ink" dir="auto">
            {c.author ?? t("someone")}
          </strong>{" "}
          {c.by_assistant && <>{t("byAssistant")} </>}
          {ago(c.created_at)}
          {c.edited_at && <> · {t("edited")}</>}
        </span>
        {children}
        {mine && body === null && (
          <span className="-my-1 flex shrink-0">
            <Tooltip label={t("edit")}>
              <ActionIcon
                size="sm"
                variant="subtle"
                color="gray"
                aria-label={t("edit")}
                onClick={() => {
                  setBody(c.body);
                  requestAnimationFrame(() => field.current?.focus());
                }}
              >
                <IconPencil size={14} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
            <Tooltip label={t("delete")}>
              <ActionIcon
                size="sm"
                variant="subtle"
                color="gray"
                aria-label={t("delete")}
                loading={remove.isPending}
                onClick={() =>
                  void sure("fileComment", {}, () => remove.mutate(c.id, { onError: notify.error }))
                }
              >
                <IconTrash size={14} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </span>
        )}
      </div>
      {body === null ? (
        <p className="m-0 text-sm [overflow-wrap:anywhere] whitespace-pre-wrap" dir="auto">
          {c.body}
        </p>
      ) : (
        <form
          className="flex flex-col gap-2"
          aria-label={t("edit")}
          onSubmit={(e) => {
            e.preventDefault();
            change.mutate(
              { id: c.id, body: body.trim() },
              { onSuccess: () => setBody(null), onError: notify.error },
            );
          }}
        >
          <Textarea
            ref={field}
            aria-label={t("edit")}
            value={body}
            onChange={(e) => setBody(e.currentTarget.value)}
            autosize
            minRows={2}
            maxRows={10}
            maxLength={MAX_COMMENT}
            dir="auto"
          />
          <div className="flex justify-end gap-2">
            <Button size="compact-sm" variant="default" onClick={() => setBody(null)}>
              {tc("cancel")}
            </Button>
            <DisabledReason
              reason={!body.trim() ? t("nothing") : body.trim() === c.body ? tc("nothingChanged") : null}
            >
              <Button
                type="submit"
                size="compact-sm"
                disabled={!body.trim() || body.trim() === c.body}
                loading={change.isPending}
              >
                {t("saveEdit")}
              </Button>
            </DisabledReason>
          </div>
        </form>
      )}
    </div>
  );
}
