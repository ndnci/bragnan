"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { useSessionStorage } from "@mantine/hooks";
import { IconArrowLeft, IconArrowUpRight } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useLayoutEffect, useMemo, useRef } from "react";
import type { TileConfig } from "@bragnan/client/pages";
import { useOffered } from "@/lib/access";
import { useMe } from "@/lib/api";
import { useMarkThread, useSpaceThread, useSpaceThreads } from "@/lib/spaces";
import { useUi } from "@/lib/store";
import type { WorkspaceLook } from "@/lib/workspaces";
import { useWorkspaceLabel } from "../WorkspaceIcon";
import { ThreadLine } from "../panels/spaces/Conversations";
import { Exchange, saidIn, ThreadBox } from "../panels/spaces/ThreadScreen";
import { WriteInSpace } from "../panels/spaces/WriteInSpace";
import { Select } from "../Select";
import { Failed } from "./parts";
import { TileSkeleton } from "./Waiting";

/** Nearer than this to its end, a conversation stays there while it grows. */
const NEAR = 80;

/** What a shared space says to Bragnan, read and answered without leaving the page. Each person sees what they see in the space. */
export function SpaceTile({ id, config }: { id: string; config: TileConfig }) {
  const t = useTranslations("pages.space");
  const me = useMe().data;
  const offered = useOffered("space_threads");
  /** The one that was opened from the list, in this window. */
  const [opened, setOpened] = useSessionStorage<string | null>({
    key: `bragnan.space.${id}`,
    defaultValue: null,
    getInitialValueInEffect: false,
  });
  if (!me) return <TileSkeleton kind="space" />;
  const space = me.workspaces.find((w) => w.id === config.space_id && w.kind !== "personal");
  if (!space || !offered) return <p className="m-0 text-sm text-muted">{t(offered ? "notIn" : "off")}</p>;
  if (config.thread_id) return <InThread key={config.thread_id} id={config.thread_id} space={space} />;
  if (opened) return <InThread key={opened} id={opened} space={space} onBack={() => setOpened(null)} />;
  return <InSpace space={space} onOpen={setOpened} />;
}

/** The last conversations of a space, and the box to begin another. */
export function InSpace({ space, onOpen }: { space: WorkspaceLook; onOpen: (thread: string) => void }) {
  const t = useTranslations("pages.space");
  const threads = useSpaceThreads(space.id);
  return (
    <div className="page-talk">
      <div className="page-talk-said">
        {threads.isError && !threads.data ? (
          <Failed error={threads.error} />
        ) : !threads.data ? (
          <TileSkeleton kind="space" />
        ) : threads.data.length === 0 ? (
          <p className="m-0 text-sm text-muted">{t(space.role === "viewer" ? "emptyRead" : "empty")}</p>
        ) : (
          <ul className="m-0 -mx-2 flex list-none flex-col gap-0.5 p-0">
            {threads.data.map((x) => (
              <ThreadLine key={x.id} within thread={x} onOpen={() => onOpen(x.id)} />
            ))}
          </ul>
        )}
      </div>
      {space.role !== "viewer" && <WriteInSpace space={space} onSent={onOpen} />}
    </div>
  );
}

function InThread({ id, space, onBack }: { id: string; space: WorkspaceLook; onBack?: () => void }) {
  const t = useTranslations("spaces");
  const tt = useTranslations("pages.tile");
  const go = useUi((s) => s.go);
  const read = useSpaceThread(id);
  const thread = read.data?.pages[0]?.thread;
  const said = useMemo(() => saidIn(read.data?.pages), [read.data]);

  // Read once the person opened it or touched it: a page left open on a screen reads nothing for them.
  const unread = thread?.unread ?? false;
  const { mutate: mark } = useMarkThread(id);
  const seen = () => {
    if (unread) mark({ seen: true });
  };
  const opened = useRef(onBack !== undefined);
  const loaded = thread !== undefined;
  useEffect(() => {
    if (!loaded) return;
    if (unread && opened.current) mark({ seen: true });
    opened.current = false;
  }, [loaded, unread, mark]);

  // It opens at its end and stays there while it grows, unless the person went up to read.
  const box = useRef<HTMLDivElement>(null);
  const lines = useRef<HTMLOListElement>(null);
  const atEnd = useRef(true);
  const last = said.at(-1);
  const mine = last?.mine ? last.run_id : null;
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || !lines.current) return;
    if (mine) atEnd.current = true;
    const follow = () => {
      if (atEnd.current) el.scrollTop = el.scrollHeight;
    };
    follow();
    const grows = new ResizeObserver(follow);
    grows.observe(lines.current);
    return () => grows.disconnect();
  }, [mine, thread?.id]);

  const head = (
    <div className="flex flex-none items-center gap-1 pb-1">
      {onBack && (
        <Tooltip label={t("back")}>
          <ActionIcon variant="subtle" color="gray" aria-label={t("back")} onClick={onBack}>
            <IconArrowLeft size={17} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      )}
      <h3 className="m-0 min-w-0 flex-1 truncate text-[13px] font-medium" dir="auto">
        {thread?.title}
      </h3>
      {/* One that is always the same opens from the top of the widget. */}
      {onBack && thread && (
        <Tooltip label={tt("open", { name: thread.title })}>
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={tt("open", { name: thread.title })}
            onClick={() => go({ panel: "spaces", thread: id })}
          >
            <IconArrowUpRight size={17} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      )}
    </div>
  );
  return (
    <div className="page-talk" onPointerDownCapture={seen} onFocusCapture={seen}>
      {head}
      {!thread ? (
        <div className="page-talk-said">
          {read.isError ? <Failed error={read.error} /> : <TileSkeleton kind="space" />}
        </div>
      ) : (
        <>
          <div
            ref={box}
            className="page-talk-said"
            onScroll={(e) => {
              const el = e.currentTarget;
              atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < NEAR;
            }}
          >
            {read.hasNextPage && (
              <Button
                variant="subtle"
                size="compact-xs"
                className="mx-auto mb-2 block"
                loading={read.isFetchingNextPage}
                onClick={() => void read.fetchNextPage()}
              >
                {t("older")}
              </Button>
            )}
            <ol ref={lines} className="m-0 flex list-none flex-col gap-5 p-0">
              {said.map((s) => (
                <Exchange key={s.run_id} said={s} space={space} thread={id} />
              ))}
            </ol>
          </div>
          <ThreadBox thread={thread} space={space} said={said} />
        </>
      )}
    </div>
  );
}

const ALL = "all";

/** Which space, then all its conversations or always the same one. */
export function SpaceFields({
  config,
  errors,
  onChange,
}: {
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.space");
  const ts = useTranslations("spaces");
  const label = useWorkspaceLabel();
  const openSettings = useUi((s) => s.openSettings);
  const shared = (useMe().data?.workspaces ?? []).filter((w) => w.kind !== "personal");
  const space = shared.find((w) => w.id === config.space_id);
  const threads = useSpaceThreads(space?.id ?? "", space !== undefined).data;
  return (
    <>
      <Select
        data-autofocus
        label={t("which")}
        description={t("whichAbout")}
        placeholder={t("choose")}
        nothingFoundMessage={ts("none.title")}
        allowDeselect={false}
        value={space?.id ?? null}
        error={errors.space_id}
        data={shared.map((w) => ({ value: w.id, label: label(w) }))}
        actions={[{ label: ts("none.make"), run: () => openSettings("people") }]}
        onChange={(space_id) => onChange(space_id ? { space_id } : {})}
      />
      {space && (
        <Select
          label={t("shown")}
          allowDeselect={false}
          value={config.thread_id ?? ALL}
          error={errors.thread_id}
          data={[
            { value: ALL, label: t("all"), hint: t("allAbout") },
            ...(threads ?? []).map((x) => ({
              value: x.id,
              label: x.title,
              hint: x.people.join(", ") || undefined,
            })),
          ]}
          onChange={(thread) =>
            onChange({ space_id: space.id, ...(thread && thread !== ALL && { thread_id: thread }) })
          }
        />
      )}
    </>
  );
}
