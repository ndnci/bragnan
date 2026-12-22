"use client";

import "../requests/requests.css";
import { Button, SegmentedControl, TextInput } from "@mantine/core";
import { useDebouncedValue, useMediaQuery } from "@mantine/hooks";
import { CARD_STATES, type CardState } from "@bragnan/client/cards";
import {
  IconCards,
  IconChartBubble,
  IconMessages,
  IconSearch,
  IconSparkles,
  IconTable,
  type Icon as TablerIcon,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  keepView,
  keptView,
  REQUEST_VIEWS,
  topicsOf,
  useRequestTopics,
  type RequestTopic,
  type RequestsView,
  type TopicSort,
} from "@/lib/requests";
import { usePanelPage } from "@/lib/scrollMemory";
import { usePanelRoute, useUi } from "@/lib/store";
import { MultiSelect, Select } from "../Select";
import { AskForRequests } from "./requests/AskForRequests";
import { SearchRequests } from "./requests/SearchRequests";
import { TopicsCanvas } from "./requests/TopicsCanvas";
import { TopicsCards } from "./requests/TopicsCards";
import { TopicsTable } from "./requests/TopicsTable";
import { Empty, ListSkeleton } from "./ui";

const VIEW_ICONS: Record<RequestsView, TablerIcon> = {
  table: IconTable,
  cards: IconCards,
  canvas: IconChartBubble,
};

const WAYS = [
  { value: "topics", icon: IconMessages },
  { value: "search", icon: IconSearch },
  { value: "find", icon: IconSparkles },
] as const;
type Way = (typeof WAYS)[number]["value"];

/** Which way first when a sort is chosen: the most and the latest, but names from A. */
const ascendingFirst = (sort: TopicSort) => sort === "title";
const SORTS = [
  "last_asked",
  "first_asked",
  "title",
  "requests",
  "tokens",
  "cost",
] as const satisfies readonly TopicSort[];

/** Every request (ADR-0119): all the topics, and looking for one request by its words or with the assistant. */
export default function RequestsPanel() {
  const t = useTranslations("allRequests");
  const { view: asked } = usePanelRoute("requests");
  const go = useUi((s) => s.go);
  const [last, setLast] = useState(keptView);
  const way: Way = asked === "search" || asked === "find" ? asked : "topics";
  const view = asked && asked !== "search" && asked !== "find" ? asked : last;
  usePanelPage(1, way === "topics" ? view : way);

  return (
    <div className="flex min-h-[520px] flex-col gap-4">
      <SegmentedControl
        data-views
        data-guide="requests.find"
        size="xs"
        className="self-start max-sm:self-stretch"
        value={way}
        onChange={(v) =>
          go({ panel: "requests", view: v === "topics" ? view : (v as Exclude<Way, "topics">) })
        }
        aria-label={t("way")}
        data={WAYS.map(({ value, icon }) => ({
          value,
          label: <Labelled icon={icon}>{t(`ways.${value}`)}</Labelled>,
        }))}
      />
      {way === "topics" && (
        <Topics
          view={view}
          onView={(v) => {
            setLast(v);
            keepView(v);
            go({ panel: "requests", view: v });
          }}
        />
      )}
      {way === "search" && <SearchRequests />}
      {way === "find" && <AskForRequests />}
    </div>
  );
}

function Labelled({ icon: Icon, children }: { icon: TablerIcon; children: string }) {
  return (
    <span className="inline-flex items-center gap-1">
      <Icon size={14} aria-hidden="true" />
      {children}
    </span>
  );
}

function Topics({ view, onView }: { view: RequestsView; onView: (view: RequestsView) => void }) {
  const t = useTranslations("allRequests");
  const states = useTranslations("cards.state");
  const narrow = useMediaQuery("(max-width: 639px)");
  const [q, setQ] = useState("");
  const [words] = useDebouncedValue(q.trim(), 250);
  const [only, setOnly] = useState<CardState[]>([]);
  const [order, setOrder] = useState<{ sort: TopicSort; ascending: boolean }>({
    sort: "last_asked",
    ascending: false,
  });
  const topics = useRequestTopics({ q: words, states: only, ...order });
  const list = topicsOf(topics.data?.pages);
  const total = topics.data?.pages.at(-1)?.total ?? 0;
  const open = useOpenTopic();
  const shown = { topics: list, onOpen: open };

  return (
    <>
      <div className="flex flex-wrap items-end gap-3">
        <TextInput
          className="min-w-[180px] flex-1 max-sm:basis-full"
          size="xs"
          label={t("filter")}
          leftSection={<IconSearch size={14} aria-hidden="true" />}
          maxLength={200}
          value={q}
          onChange={(e) => setQ(e.currentTarget.value)}
        />
        <MultiSelect
          className="max-w-full max-sm:min-w-0 max-sm:flex-1 max-sm:basis-[45%] sm:min-w-[180px]"
          size="xs"
          label={t("states")}
          placeholder={t("anyState")}
          data={CARD_STATES.map((s) => ({ value: s, label: states(s) }))}
          value={only}
          onChange={(v) => setOnly(CARD_STATES.filter((s) => v.includes(s)))}
        />
        {/* The table is sorted by its own headers, where it has them. */}
        {(view !== "table" || narrow) && (
          <Select
            className="max-sm:min-w-0 max-sm:flex-1 max-sm:basis-[45%] sm:min-w-[170px]"
            size="xs"
            label={t("sort")}
            allowDeselect={false}
            data={SORTS.map((s) => ({ value: s, label: t(`sorts.${s}`) }))}
            value={order.sort}
            onChange={(v) => {
              const sort = SORTS.find((s) => s === v);
              if (sort) setOrder({ sort, ascending: ascendingFirst(sort) });
            }}
          />
        )}
        <SegmentedControl
          data-views
          size="xs"
          className="max-sm:w-full"
          value={view}
          onChange={(v) => onView(v as RequestsView)}
          aria-label={t("view")}
          data={REQUEST_VIEWS.map((v) => ({
            value: v,
            label: <Labelled icon={VIEW_ICONS[v]}>{t(`views.${v}`)}</Labelled>,
          }))}
        />
      </div>
      {topics.isLoading ? (
        <ListSkeleton rows={6} />
      ) : topics.isError ? (
        <Empty>{t("failed")}</Empty>
      ) : list.length === 0 ? (
        <Empty>{words || only.length > 0 ? t("noMatch") : t("empty")}</Empty>
      ) : (
        <>
          {view === "table" && (
            <TopicsTable
              {...shown}
              {...order}
              onSort={(sort) =>
                setOrder((o) => ({ sort, ascending: o.sort === sort ? !o.ascending : ascendingFirst(sort) }))
              }
            />
          )}
          {view === "cards" && <TopicsCards {...shown} />}
          {view === "canvas" && <TopicsCanvas {...shown} />}
          <div className="flex items-center justify-between gap-3 text-xs text-muted">
            <span role="status">{t("shown", { shown: list.length, total })}</span>
            {topics.hasNextPage && (
              <Button
                size="xs"
                variant="default"
                loading={topics.isFetchingNextPage}
                onClick={() => void topics.fetchNextPage()}
              >
                {t("more")}
              </Button>
            )}
          </div>
        </>
      )}
    </>
  );
}

/** Shows the request of a topic that matters now; the next messages go on with the topic. */
function useOpenTopic() {
  const openCard = useUi((s) => s.openCard);
  return (topic: RequestTopic) => openCard(topic);
}
