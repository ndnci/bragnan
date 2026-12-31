"use client";

import { ActionIcon, CloseButton, Kbd, UnstyledButton, Tooltip } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { createSpotlight, Spotlight } from "@mantine/spotlight";
import {
  IconBrain,
  IconChecklist,
  IconFile,
  IconHistory,
  IconSearch,
  IconTable,
  IconUser,
} from "@tabler/icons-react";
import { unwrap } from "@bragnan/sdk";
import { useQuery } from "@tanstack/react-query";
import { useMessages, useTranslations } from "next-intl";
import { useRef, useState, type CSSProperties, type ReactNode } from "react";
import { sectionsFor } from "@/lib/access";
import { api, fileKeys, useAgentReady, useCancelRun, useMe } from "@/lib/api";
import { menuFor, placesApart } from "@/lib/menu";
import { rich } from "@/lib/rich";
import { useFindAnything } from "@/lib/requests";
import { matchesSearch, messageStrings } from "@/lib/search";
import { useUi } from "@/lib/store";
import { tableKeys } from "@/lib/tables";
import { useNotify } from "./panels/ui";
import { AskBragnan, FoundByBragnan } from "./SearchWithBragnan";

const [store, spotlight] = createSpotlight();
/** From elsewhere than its button (components/RightClick.tsx). */
export const openSearch = () => spotlight.open();

const visuallyHidden: CSSProperties = {
  position: "absolute",
  width: 1,
  height: 1,
  minHeight: 0,
  padding: 0,
  overflow: "hidden",
  clipPath: "inset(50%)",
  whiteSpace: "nowrap",
};

/** Live results need at least this many characters. */
const MIN_LIVE = 2;

type Result = {
  key: string;
  label: string;
  description?: string;
  icon: ReactNode;
  /** Shown first when the query is in the label itself. */
  strong: boolean;
  run: () => void;
};

/** Global search (Ctrl/⌘ K): places, settings sections, your requests, memories, files, tasks, tables and people. */
export function Search() {
  const t = useTranslations("search");
  const tm = useTranslations("menu.items");
  const ts = useTranslations("settings.tabs");
  const tt = useTranslations("tasks.statuses");
  const messages = useMessages();
  const ui = useUi.getState();
  const [query, setQuery] = useState("");
  const [q] = useDebouncedValue(query.trim(), 200);
  const live = q.length >= MIN_LIVE;
  const me = useMe().data;
  const role = me?.role;
  const notify = useNotify();
  const agent = useAgentReady();
  const find = useFindAnything();
  const cancel = useCancelRun();
  // What Bragnan was asked to look for: its results stay while these words do.
  const [asked, setAsked] = useState<{ id: string; words: string } | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const words = query.trim();
  const byBragnan = asked?.words === words ? asked : null;
  const ask = () => {
    if (find.isPending) return;
    find.mutate(words, {
      onSuccess: ({ run }) => setAsked({ id: run.id, words }),
      onError: notify.error,
    });
  };
  const close = () => {
    // Nobody reads the answer of a closed window; one that is over is left as it is.
    if (asked) cancel.mutate(asked.id, { onError: () => undefined });
    setAsked(null);
    setQuery("");
  };

  const files = useQuery({
    // Among the files: one that was just sent is found at once.
    queryKey: [...fileKeys.all, "search", q],
    enabled: live,
    queryFn: () => unwrap(api.GET("/api/v1/files", { params: { query: { q, everywhere: true } } })),
  });
  const tasks = useQuery({
    queryKey: ["search", "tasks", q],
    enabled: live,
    queryFn: () => unwrap(api.GET("/api/v1/tasks", { params: { query: { q, place: "all" } } })),
  });
  const requests = useQuery({
    queryKey: ["search", "requests", q],
    enabled: live,
    queryFn: () => unwrap(api.GET("/api/v1/runs/recent", { params: { query: { q, limit: 6 } } })),
  });
  const memories = useQuery({
    queryKey: ["search", "memories", q],
    enabled: live,
    queryFn: () =>
      unwrap(api.POST("/api/v1/memory/search", { body: { query: q, documents: false, limit: 6 } })),
  });
  const people = useQuery({
    queryKey: ["search", "people", q],
    enabled: live,
    queryFn: () => unwrap(api.GET("/api/v1/people", { params: { query: { q } } })),
  });

  const tabled = me?.features?.includes("tables") ?? false;
  const rows = useQuery({
    queryKey: [...tableKeys.all, "search", q],
    enabled: live && tabled,
    queryFn: () => unwrap(api.GET("/api/v1/tables/search", { params: { query: { q, limit: 6 } } })),
  });

  const rank = (rs: Result[]) => [...rs.filter((r) => r.strong), ...rs.filter((r) => !r.strong)];
  const strong = (label: string) => query.trim() !== "" && matchesSearch(query, label);

  const places: Result[] = rank(
    [...menuFor(me), ...placesApart]
      .map(({ id, icon: Icon }) => ({
        key: `panel-${id}`,
        label: tm(`${id}.label`),
        description: tm(`${id}.description`),
        icon: <Icon size={20} stroke={1.6} aria-hidden="true" />,
        strong: strong(tm(`${id}.label`)),
        run: () => ui.openPanel(id),
      }))
      .filter((r) => matchesSearch(query, r.label, r.description)),
  );
  const settings: Result[] = rank(
    sectionsFor(me)
      .map(({ id, panel, icon: Icon, search }) => ({
        key: `settings-${id}`,
        label: ts(id),
        description: t(`in.${panel}`),
        icon: <Icon size={20} stroke={1.6} aria-hidden="true" />,
        strong: strong(ts(id)),
        run: () => ui.openSettings(id),
        keywords: messageStrings(messages, search),
      }))
      .filter((r) => matchesSearch(query, r.label, r.keywords)),
  );
  const found = (data: Result[] | undefined) => (live ? (data ?? []).slice(0, 6) : []);
  const fileResults = found(
    files.data?.files.map((f) => ({
      key: `file-${f.id}`,
      label: f.name,
      description: f.tags.map((x) => `#${x}`).join(" ") || undefined,
      icon: <IconFile size={20} stroke={1.6} aria-hidden="true" />,
      strong: true,
      run: () => ui.openFile(f.id),
    })),
  );
  const taskResults = found(
    tasks.data?.map((x) => ({
      key: `task-${x.id}`,
      label: x.title,
      description: tt(x.status),
      icon: <IconChecklist size={20} stroke={1.6} aria-hidden="true" />,
      strong: true,
      run: () => ui.openTask(x.id),
    })),
  );
  const requestResults = found(
    requests.data?.map((r) => ({
      key: `request-${r.run_id}`,
      label: r.question,
      description: r.context_title ? t("topic", { title: r.context_title }) : undefined,
      icon: <IconHistory size={20} stroke={1.6} aria-hidden="true" />,
      strong: true,
      run: () => {
        ui.holdTopic(null);
        ui.openRequest({ id: r.run_id, question: r.question, conversationId: r.conversation_id });
      },
    })),
  );
  const memoryResults = found(
    memories.data?.hits.map((h) => ({
      key: `memory-${h.id}`,
      label: h.content.length > 140 ? `${h.content.slice(0, 140)}…` : h.content,
      icon: <IconBrain size={20} stroke={1.6} aria-hidden="true" />,
      strong: true,
      run: () => ui.openMemorySearch(q),
    })),
  );
  const personResults = found(
    people.data?.map((p) => ({
      key: `person-${p.entity_id}`,
      label: p.name,
      icon: <IconUser size={20} stroke={1.6} aria-hidden="true" />,
      strong: true,
      run: () => ui.openPerson(p.entity_id),
    })),
  );

  const rowResults = found(
    rows.data?.map((r) => ({
      key: `row-${r.row_id}`,
      label: r.title,
      description: r.table_name,
      icon: <IconTable size={20} stroke={1.6} aria-hidden="true" />,
      strong: true,
      run: () => ui.go({ panel: "tables", table: r.table_id, row: r.row_id }),
    })),
  );

  const groups: [string, Result[]][] = [
    ["places", places],
    ["settings", settings],
    ["requests", requestResults],
    ["memories", memoryResults],
    ["files", fileResults],
    ["tasks", taskResults],
    ["tables", rowResults],
    ["people", personResults],
  ];
  const count = groups.reduce((n, [, rs]) => n + rs.length, 0);
  const loading = live && [files, tasks, people, requests, memories, rows].some((found) => found.isFetching);

  return (
    <>
      <UnstyledButton
        data-guide="search"
        onClick={spotlight.open}
        aria-haspopup="dialog"
        aria-keyshortcuts="Control+K Meta+K"
        className="flex h-10 items-center gap-2 rounded-[13px] border border-line bg-surface px-3 text-sm text-muted hover:border-accent max-sm:hidden"
      >
        <IconSearch size={18} stroke={1.6} aria-hidden="true" />
        <span>{t("trigger")}</span>
        <Kbd size="xs">{t("shortcut")}</Kbd>
      </UnstyledButton>
      <Tooltip label={t("open")}>
        <ActionIcon
          variant="default"
          size={40}
          radius={13}
          aria-label={t("open")}
          data-guide="search"
          onClick={spotlight.open}
          className="sm:hidden"
        >
          <IconSearch size={20} stroke={1.6} />
        </ActionIcon>
      </Tooltip>
      <Spotlight.Root
        store={store}
        query={query}
        onQueryChange={setQuery}
        onSpotlightClose={close}
        shortcut={["mod + K"]}
        tagsToIgnore={[]}
        triggerOnContentEditable
        scrollable
        maxHeight="min(460px, 55dvh)"
        size="lg"
        radius="lg"
        title={t("title")}
        // The window's name, for screen readers: the field and its placeholder say it to the eye.
        styles={{ header: visuallyHidden }}
      >
        <Spotlight.Search
          ref={field}
          data-autofocus
          placeholder={t("placeholder")}
          aria-label={t("placeholder")}
          leftSection={<IconSearch size={20} stroke={1.6} aria-hidden="true" />}
          rightSection={<CloseButton aria-label={t("close")} onClick={spotlight.close} />}
          rightSectionPointerEvents="all"
        />
        <Spotlight.ActionsList>
          {byBragnan && <FoundByBragnan key={byBragnan.id} id={byBragnan.id} />}
          {groups.map(([group, rs]) =>
            rs.length > 0 ? (
              <Spotlight.ActionsGroup key={group} label={t(`groups.${group}`)}>
                {rs.map((r) => (
                  <Spotlight.Action
                    key={r.key}
                    label={r.label}
                    description={r.description}
                    leftSection={r.icon}
                    highlightQuery
                    onClick={r.run}
                  />
                ))}
              </Spotlight.ActionsGroup>
            ) : null,
          )}
          {count === 0 && !byBragnan && (
            <Spotlight.Empty>{loading ? t("searching") : t("empty")}</Spotlight.Empty>
          )}
          {!byBragnan && (
            <AskBragnan
              words={words}
              ready={agent.loading || agent.ready}
              asking={find.isPending}
              onAsk={ask}
              onDescribe={() => field.current?.focus()}
            />
          )}
        </Spotlight.ActionsList>
        <div className="flex items-center justify-between gap-3 border-t border-line px-4 py-2 text-xs text-muted">
          <span role="status" aria-live="polite">
            {loading ? t("searching") : t("results", { count })}
          </span>
          <span>{t.rich("keyboardHelp", rich)}</span>
        </div>
      </Spotlight.Root>
    </>
  );
}
