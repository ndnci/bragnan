"use client";

import type { Schemas } from "@bragnan/sdk";
import { ActionIcon, Button, Checkbox, Switch, TextInput, Tooltip } from "@mantine/core";
import {
  IconArchive,
  IconArrowBackUp,
  IconBrain,
  IconChevronDown,
  IconClock,
  IconMessage,
  IconPencil,
  IconPin,
  IconPinnedOff,
  IconTrash,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  useContextMessages,
  useContexts,
  useCreateContext,
  useForgetContext,
  useMergeContext,
  useSplitContext,
  useUpdateContext,
} from "@/lib/api";
import { useRelativeTime } from "@/lib/time";
import { usePanelRoute, useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { DisabledReason, Fact, InfoBadge, SubmitButton } from "../../Explain";
import { GuidanceLine } from "../Guidance";
import { Card, Empty, useNotify, ListSkeleton } from "../ui";
import { Select } from "../../Select";

type Context = Schemas["Context"];

/** Contexts: the topics the agent files messages under (M-002). */
export function Topics() {
  const t = useTranslations("memory");
  const [archived, setArchived] = useState(false);
  const contexts = useContexts(archived);
  const { id: open } = usePanelRoute("memory");
  const go = useUi((s) => s.go);
  const create = useCreateContext();
  const notify = useNotify();
  const [title, setTitle] = useState("");

  return (
    <div className="flex flex-col gap-4">
      <Card
        id="topics-title"
        title={t("topics.title")}
        intro={t("topics.intro")}
        actions={
          <Switch
            size="xs"
            color="accent"
            label={t("topics.showArchived")}
            checked={archived}
            onChange={(e) => setArchived(e.currentTarget.checked)}
          />
        }
      >
        {!contexts.data ? (
          <ListSkeleton />
        ) : contexts.data.length === 0 ? (
          <Empty>{t("topics.none")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0">
            {contexts.data.map((c) => (
              <TopicRow
                key={c.id}
                context={c}
                others={contexts.data.filter((o) => o.id !== c.id)}
                open={open === c.id}
                onToggle={() => go({ panel: "memory", tab: "topics", id: open === c.id ? undefined : c.id })}
              />
            ))}
          </ul>
        )}
        <form
          className="flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            create.mutate(title.trim(), {
              onError: notify.error,
              onSuccess: () => setTitle(""),
            });
          }}
        >
          <TextInput
            className="words"
            size="xs"
            label={t("topics.new")}
            value={title}
            onChange={(e) => setTitle(e.currentTarget.value)}
          />
          <SubmitButton size="xs" disabled={!title.trim()} loading={create.isPending}>
            {t("topics.create")}
          </SubmitButton>
        </form>
      </Card>
    </div>
  );
}

function TopicRow({
  context: c,
  others,
  open,
  onToggle,
}: {
  context: Context;
  others: Context[];
  open: boolean;
  onToggle: () => void;
}) {
  const t = useTranslations("memory");
  const ago = useRelativeTime();
  const update = useUpdateContext();
  const sure = useSure();
  const forget = useForgetContext();
  const notify = useNotify();
  const [renaming, setRenaming] = useState<string | null>(null);

  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <div className="words">
          {renaming === null ? (
            <button
              type="button"
              className="m-0 flex cursor-pointer items-center gap-1.5 border-0 bg-transparent p-0 text-start text-sm font-medium text-inherit"
              aria-expanded={open}
              onClick={onToggle}
            >
              {c.title}
              <IconChevronDown
                size={14}
                aria-hidden="true"
                className={`shrink-0 text-muted transition-transform motion-reduce:transition-none ${open ? "rotate-180" : ""}`}
              />
            </button>
          ) : (
            <form
              className="flex items-end gap-2"
              onSubmit={(e) => {
                e.preventDefault();
                update.mutate(
                  { id: c.id, title: renaming.trim() },
                  { onError: notify.error, onSuccess: () => setRenaming(null) },
                );
              }}
            >
              <TextInput
                className="min-w-0 flex-1"
                size="xs"
                aria-label={t("topics.rename")}
                value={renaming}
                onChange={(e) => setRenaming(e.currentTarget.value)}
              />
              <Button type="submit" size="xs" loading={update.isPending}>
                {t("actions.save")}
              </Button>
            </form>
          )}
          <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-muted">
            <Fact icon={IconMessage} info={t("topics.messagesInfo")}>
              {t("topics.messages", { count: c.message_count })}
            </Fact>
            <Fact icon={IconBrain} info={t("topics.memoriesInfo")}>
              {t("topics.memories", { count: c.memory_count })}
            </Fact>
            <Fact icon={IconClock} info={t("topics.activeInfo")}>
              {ago(c.last_active_at)}
            </Fact>
            {c.pinned && (
              <InfoBadge info={t("topics.pinnedInfo")} size="xs" variant="light" color="accent">
                {t("topics.pinned")}
              </InfoBadge>
            )}
            {c.guided && (
              <InfoBadge info={t("topics.guidedInfo")} size="xs" variant="light" color="accent">
                {t("topics.guided")}
              </InfoBadge>
            )}
          </div>
          {c.summary && <p className="m-0 mt-1 text-xs text-muted">{c.summary}</p>}
        </div>
        <div className="ms-auto flex shrink-0 items-center gap-1">
          <Tooltip label={t("topics.rename")}>
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={t("topics.rename")}
              onClick={() => setRenaming(c.title)}
            >
              <IconPencil size={16} />
            </ActionIcon>
          </Tooltip>
          <Tooltip label={c.pinned ? t("topics.unpin") : t("topics.pin")}>
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={c.pinned ? t("topics.unpin") : t("topics.pin")}
              onClick={() => update.mutate({ id: c.id, pinned: !c.pinned }, { onError: notify.error })}
            >
              {c.pinned ? <IconPinnedOff size={16} /> : <IconPin size={16} />}
            </ActionIcon>
          </Tooltip>
          <Tooltip label={c.archived_at ? t("topics.unarchive") : t("topics.archive")}>
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={c.archived_at ? t("topics.unarchive") : t("topics.archive")}
              onClick={() => update.mutate({ id: c.id, archived: !c.archived_at }, { onError: notify.error })}
            >
              {c.archived_at ? <IconArrowBackUp size={16} /> : <IconArchive size={16} />}
            </ActionIcon>
          </Tooltip>
          <Tooltip label={t("actions.forget")}>
            <ActionIcon
              variant="subtle"
              color="red"
              aria-label={t("actions.forget")}
              loading={forget.isPending}
              onClick={() =>
                void sure("topic", { name: c.title }, () =>
                  forget.mutate({ id: c.id, with_messages: false }, { onError: notify.error }),
                )
              }
            >
              <IconTrash size={16} />
            </ActionIcon>
          </Tooltip>
        </div>
      </div>
      {open && <TopicDetail context={c} others={others} />}
    </li>
  );
}

function TopicDetail({ context: c, others }: { context: Context; others: Context[] }) {
  const t = useTranslations("memory");
  const messages = useContextMessages(c.id);
  const merge = useMergeContext();
  const split = useSplitContext();
  const notify = useNotify();
  const [into, setInto] = useState<string | null>(null);
  const [picked, setPicked] = useState<string[]>([]);
  const [title, setTitle] = useState("");

  return (
    <div className="flex flex-col gap-3">
      <GuidanceLine place={{ kind: "topic", id: c.id }} name={c.title} />
      {!messages.data ? (
        <ListSkeleton />
      ) : messages.data.length === 0 ? (
        <Empty>{t("topics.noMessages")}</Empty>
      ) : (
        <ul className="m-0 flex max-h-64 list-none flex-col gap-1 overflow-y-auto p-0">
          {messages.data.map((m) => (
            <li key={m.id}>
              <Checkbox
                size="xs"
                checked={picked.includes(m.id)}
                onChange={(e) =>
                  setPicked(e.currentTarget.checked ? [...picked, m.id] : picked.filter((p) => p !== m.id))
                }
                label={
                  <span className="text-xs">
                    <span className="text-muted">
                      {m.role === "user" ? t("topics.you") : t("topics.agent")}:{" "}
                    </span>
                    {m.content.length > 200 ? `${m.content.slice(0, 200)}…` : m.content}
                  </span>
                }
              />
            </li>
          ))}
        </ul>
      )}
      <div className="flex flex-wrap items-end gap-2">
        <TextInput
          className="words"
          size="xs"
          label={t("topics.splitTitle")}
          value={title}
          onChange={(e) => setTitle(e.currentTarget.value)}
        />
        <DisabledReason reason={picked.length === 0 || !title.trim() ? t("topics.splitNeeds") : null}>
          <Button
            size="xs"
            variant="default"
            disabled={picked.length === 0 || !title.trim()}
            loading={split.isPending}
            onClick={() =>
              split.mutate(
                { id: c.id, title: title.trim(), message_ids: picked },
                {
                  onError: notify.error,
                  onSuccess: () => {
                    setPicked([]);
                    setTitle("");
                  },
                },
              )
            }
          >
            {t("topics.split", { count: picked.length })}
          </Button>
        </DisabledReason>
      </div>
      {others.length > 0 && (
        <div className="flex flex-wrap items-end gap-2">
          <Select
            className="words"
            size="xs"
            label={t("topics.mergeInto")}
            value={into}
            onChange={setInto}
            data={others.map((o) => ({ value: o.id, label: o.title }))}
          />
          <DisabledReason reason={into ? null : t("topics.mergeNeeds")}>
            <Button
              size="xs"
              variant="default"
              disabled={!into}
              loading={merge.isPending}
              onClick={() => into && merge.mutate({ id: c.id, into }, { onError: notify.error })}
            >
              {t("topics.merge")}
            </Button>
          </DisabledReason>
        </div>
      )}
    </div>
  );
}
