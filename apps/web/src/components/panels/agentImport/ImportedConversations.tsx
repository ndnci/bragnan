"use client";

import { ActionIcon, Button, Modal, SegmentedControl, TextInput, Tooltip } from "@mantine/core";
import { useDebouncedValue, useMediaQuery } from "@mantine/hooks";
import {
  IconArrowLeft,
  IconBulb,
  IconGitBranch,
  IconMessages,
  IconPaperclip,
  IconRepeat,
  IconRobot,
  IconSearch,
  IconTool,
  type Icon,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useImportedConversations,
  useImportedMessages,
  type ImportedConversation,
  type ImportedMessage,
} from "@/lib/api";
import { assistantBrands } from "@/lib/brands";
import { useUi } from "@/lib/store";
import { ServiceMark } from "../../BrandLogo";
import { InfoBadge } from "../../Explain";
import { Markdown } from "../../Markdown";
import { CodeBlock } from "../../answer/CodeBlock";
import { Card, Empty, ListSkeleton } from "../ui";

const KIND_ICONS: Record<string, Icon> = {
  chat: IconMessages,
  branch: IconGitBranch,
  helper: IconRobot,
  automation: IconRepeat,
};

/** Every conversation that came from another assistant, to search and to read as it was written. */
export function ImportedConversations({ opened }: { opened: string | undefined }) {
  const t = useTranslations("agentImports.conversations");
  const go = useUi((s) => s.go);
  const [byItself, setByItself] = useState(false);
  const [typed, setTyped] = useState("");
  const [search] = useDebouncedValue(typed.trim(), 250);
  const list = useImportedConversations({ search, byItself });
  const rows = list.data?.pages.flatMap((p) => p.conversations) ?? [];
  const total = list.data?.pages[0]?.total ?? 0;
  const read = (id?: string) =>
    go({ panel: "account", section: "import", view: id ? "conversations" : undefined, entry: id });
  return (
    <Card id="agent-import-conversations" title={t("title")} intro={t("intro")}>
      <div className="flex flex-wrap items-center gap-3">
        <SegmentedControl
          data-views
          size="xs"
          value={byItself ? "itself" : "chats"}
          onChange={(v) => setByItself(v === "itself")}
          data={[
            { value: "chats", label: t("views.chats") },
            { value: "itself", label: t("views.itself") },
          ]}
        />
        <TextInput
          size="xs"
          className="min-w-48 flex-1"
          type="search"
          value={typed}
          onChange={(e) => setTyped(e.currentTarget.value)}
          leftSection={<IconSearch size={14} aria-hidden="true" />}
          placeholder={t("search")}
          aria-label={t("search")}
        />
      </div>
      {list.isPending ? (
        <ListSkeleton rows={3} />
      ) : rows.length === 0 ? (
        <Empty>{t(search ? "notFound" : byItself ? "noneItself" : "none")}</Empty>
      ) : (
        <>
          <small className="text-[11px] text-muted" aria-live="polite">
            {t("total", { count: total })}
          </small>
          <Rows rows={rows} onOpen={read} />
          {list.hasNextPage && (
            <Button
              size="xs"
              variant="default"
              className="self-center"
              loading={list.isFetchingNextPage}
              onClick={() => void list.fetchNextPage()}
            >
              {t("more")}
            </Button>
          )}
        </>
      )}
      {opened && <Reader key={opened} id={opened} onClose={() => read()} />}
    </Card>
  );
}

function Rows({ rows, onOpen }: { rows: ImportedConversation[]; onOpen: (id: string) => void }) {
  const t = useTranslations("agentImports");
  const format = useFormatter();
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0">
      {rows.map((c) => {
        const Mark = KIND_ICONS[c.kind] ?? IconMessages;
        return (
          <li key={c.id}>
            <button
              type="button"
              data-testid="imported-conversation"
              className="flex w-full cursor-pointer items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2 text-start hover:border-accent"
              onClick={() => onOpen(c.id)}
            >
              <Mark size={18} className="shrink-0 text-accent" aria-hidden="true" />
              <span className="min-w-0 flex-1">
                <b className="block truncate text-[13px] font-medium text-ink">
                  {c.title ?? t("conversations.untitled")}
                </b>
                <small className="block truncate text-[11px] text-muted">
                  {[
                    format.dateTime(new Date(c.last_at), { dateStyle: "medium" }),
                    t("conversations.messages", { count: c.messages }),
                    c.channel,
                    c.beside > 0 && t("conversations.beside", { count: c.beside }),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </small>
              </span>
              <ServiceMark
                brand={assistantBrands[c.platform]}
                name={t(`platforms.${c.platform}`)}
                size={18}
              />
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** One conversation, as it was: its text with its shape, what was done for each answer folded under it. */
function Reader({ id, onClose }: { id: string; onClose: () => void }) {
  const t = useTranslations("agentImports");
  const tc = useTranslations("common");
  const format = useFormatter();
  const phone = useMediaQuery("(max-width: 48em)");
  // What goes with the conversation is read in the same window.
  const [inside, setInside] = useState<string | null>(null);
  const shown = inside ?? id;
  const messages = useImportedMessages(shown);
  const beside = useImportedConversations({ beside: id });
  const others = beside.data?.pages.flatMap((p) => p.conversations) ?? [];
  const about = messages.data?.pages[0]?.conversation;
  const rows = messages.data?.pages.flatMap((p) => p.messages) ?? [];
  return (
    <Modal
      opened
      onClose={onClose}
      size="xl"
      fullScreen={phone}
      title={about ? (about.title ?? t("conversations.untitled")) : t("conversations.title")}
      closeButtonProps={{ "aria-label": tc("close") }}
    >
      <div className="flex flex-col gap-4" data-testid="imported-reader">
        <div className="flex flex-wrap items-center gap-2 text-xs text-muted">
          {inside && (
            <Tooltip label={tc("back")}>
              <ActionIcon variant="default" size="sm" aria-label={tc("back")} onClick={() => setInside(null)}>
                <IconArrowLeft size={14} />
              </ActionIcon>
            </Tooltip>
          )}
          {about && (
            <>
              <InfoBadge info={t("platformInfo")} size="sm" variant="light">
                {t(`platforms.${about.platform}`)}
              </InfoBadge>
              <span>
                {[
                  format.dateTime(new Date(about.started_at), { dateStyle: "long" }),
                  t("conversations.messages", { count: about.messages }),
                  about.channel,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
            </>
          )}
        </div>
        {!inside && others.length > 0 && (
          <details className="rounded-xl border border-line bg-surface px-3 py-2">
            <summary className="cursor-pointer text-[13px]">
              {t("conversations.beside", { count: beside.data?.pages[0]?.total ?? others.length })}
            </summary>
            <div className="mt-3">
              <Rows rows={others} onOpen={setInside} />
              {beside.hasNextPage && (
                <Button
                  size="xs"
                  variant="default"
                  className="mt-2"
                  loading={beside.isFetchingNextPage}
                  onClick={() => void beside.fetchNextPage()}
                >
                  {t("conversations.more")}
                </Button>
              )}
            </div>
          </details>
        )}
        {messages.isPending ? (
          <ListSkeleton rows={4} />
        ) : messages.isError ? (
          <Empty>{t("conversations.gone")}</Empty>
        ) : (
          <ol className="m-0 flex list-none flex-col gap-4 p-0">
            {rows.map((m) => (
              <Said key={m.id} message={m} />
            ))}
          </ol>
        )}
        {messages.hasNextPage && (
          <Button
            size="xs"
            variant="default"
            className="self-center"
            loading={messages.isFetchingNextPage}
            onClick={() => void messages.fetchNextPage()}
          >
            {t("conversations.moreMessages")}
          </Button>
        )}
      </div>
    </Modal>
  );
}

function Said({ message: m }: { message: ImportedMessage }) {
  const t = useTranslations("agentImports.conversations");
  const format = useFormatter();
  const mine = m.role === "user";
  const extra = m.extra;
  return (
    <li className={`flex max-w-full flex-col gap-1 ${mine ? "items-end" : "items-start"}`}>
      <small className="text-[11px] text-muted">
        {[
          t(mine ? "you" : "assistant"),
          extra?.model,
          format.dateTime(new Date(m.at), { dateStyle: "short", timeStyle: "short" }),
        ]
          .filter(Boolean)
          .join(" · ")}
      </small>
      {extra?.thinking && (
        <Folded icon={IconBulb} label={t("thinking")}>
          <Markdown source={extra.thinking} className="text-[13px] text-muted" />
        </Folded>
      )}
      {extra?.steps && extra.steps.length > 0 && (
        <Folded icon={IconTool} label={t("steps", { count: extra.steps.length })}>
          <ol className="m-0 flex list-none flex-col gap-3 p-0">
            {extra.steps.map((s, i) => (
              <li key={i} className="markdown flex min-w-0 flex-col gap-1">
                <b className="text-[13px] font-medium">
                  {s.tool}
                  {s.failed && (
                    <InfoBadge
                      className="ms-2"
                      size="sm"
                      variant="light"
                      color="red"
                      info={t("stepFailedInfo")}
                    >
                      {t("stepFailed")}
                    </InfoBadge>
                  )}
                </b>
                {s.input && <CodeBlock text={s.input} lang={looksLikeJson(s.input) ? "json" : ""} closed />}
                {s.output && (
                  <CodeBlock text={s.output} lang={looksLikeJson(s.output) ? "json" : ""} closed />
                )}
                {s.cut && <small className="text-[11px] text-muted">{t("stepCut")}</small>}
              </li>
            ))}
          </ol>
        </Folded>
      )}
      {m.content.trim() !== "" && (
        <div
          className={`max-w-full rounded-2xl border border-line px-4 py-3 text-sm ${
            mine ? "bg-surface sm:max-w-[85%]" : "bg-bg"
          }`}
        >
          <Markdown source={m.content} />
        </div>
      )}
      {extra?.attachments && extra.attachments.length > 0 && (
        <ul className="m-0 flex list-none flex-wrap gap-2 p-0">
          {extra.attachments.map((a, i) => (
            <li key={i}>
              <Attached name={a.name} path={a.path} file={a.file_id} />
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}

const looksLikeJson = (text: string) => /^\s*[[{]/.test(text);

function Folded({ icon: Mark, label, children }: { icon: Icon; label: string; children: React.ReactNode }) {
  return (
    <details className="w-full min-w-0 rounded-xl border border-line bg-surface px-3 py-2">
      <summary className="cursor-pointer text-xs text-muted">
        <Mark size={14} className="me-1 inline align-[-2px]" aria-hidden="true" />
        {label}
      </summary>
      <div className="mt-2 min-w-0">{children}</div>
    </details>
  );
}

/** A file of a message: its copy in Files, or its name when only that came. */
function Attached({
  name,
  path,
  file,
}: {
  name: string;
  path: string | null | undefined;
  file: string | null | undefined;
}) {
  const t = useTranslations("agentImports.conversations");
  const openFile = useUi((s) => s.openFile);
  const mark = <IconPaperclip size={14} aria-hidden="true" />;
  if (file)
    return (
      <Button size="compact-xs" variant="default" leftSection={mark} onClick={() => openFile(file)}>
        {name}
      </Button>
    );
  return (
    <Tooltip label={path ? t("attachmentAt", { path }) : t("attachmentMissing")} multiline maw={320}>
      <span
        tabIndex={0}
        className="inline-flex items-center gap-1 rounded-md border border-dashed border-line px-2 py-0.5 text-xs text-muted"
      >
        {mark}
        {name}
      </span>
    </Tooltip>
  );
}
