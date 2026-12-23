"use client";

import { createColumnHelper, rowSortingFeature, tableFeatures, useTable } from "@tanstack/react-table";
import { IconArrowDown, IconArrowsSort, IconArrowUp } from "@tabler/icons-react";
import { Tooltip } from "@mantine/core";
import { useFormatter, useTranslations } from "next-intl";
import { useBudgets } from "@/lib/api";
import { formatMoney } from "@bragnan/client/money";
import { sameWords, type RequestTopic, type TopicSort } from "@/lib/requests";
import { useRelativeTime } from "@/lib/time";
import { StateDot } from "../../requests/RequestCards";
import { stateOf } from "@bragnan/client/cards";

const features = tableFeatures({ rowSortingFeature });
const helper = createColumnHelper<typeof features, RequestTopic>();

function Moment({ at }: { at: string }) {
  const ago = useRelativeTime();
  return <time dateTime={at}>{ago(at)}</time>;
}

/** What its models read and wrote; every digit on hover. */
function Tokens({ topic }: { topic: RequestTopic }) {
  const t = useTranslations("allRequests");
  const format = useFormatter();
  if (topic.tokens === 0) return "—";
  return (
    <Tooltip label={t("tokens", { count: topic.tokens })}>
      <span>{format.number(topic.tokens, { notation: "compact", maximumFractionDigits: 1 })}</span>
    </Tooltip>
  );
}

/** What it cost. No price known for a model, or a free one: nothing to say. */
function Cost({ topic }: { topic: RequestTopic }) {
  const t = useTranslations("allRequests");
  const format = useFormatter();
  const currency = useBudgets().data?.currency;
  if (topic.cost_micros > 0 && currency) return formatMoney(format, topic.cost_micros, currency);
  return (
    <Tooltip label={t("noCost")}>
      <span>—</span>
    </Tooltip>
  );
}

/** The topic and what was asked last; on a phone, with what the other columns say. */
function Title({ topic }: { topic: RequestTopic }) {
  const t = useTranslations("cards");
  return (
    <span className="block sm:max-w-[340px]">
      <span className="flex items-center gap-2">
        <span className="flex sm:hidden">
          <StateDot card={topic} />
        </span>
        <span className="min-w-0 flex-1 truncate font-medium text-ink" dir="auto">
          {topic.title}
        </span>
      </span>
      {!sameWords(topic.question, topic.title) && (
        <span className="block truncate text-xs text-muted max-sm:ps-[17px]" dir="auto">
          {topic.question}
        </span>
      )}
      <span className="block truncate text-[11px] text-muted max-sm:ps-[17px] sm:hidden">
        {t(`state.${stateOf(topic)}`)}
        {" · "}
        <Moment at={topic.asked_at} />
        {` · ${t("count", { count: topic.requests })}`}
      </span>
    </span>
  );
}

// The columns the server can sort by have its names; it does the sorting, over every page.
const columns = helper.columns([
  helper.accessor("title", {
    id: "title",
    cell: ({ row }) => <Title topic={row.original} />,
  }),
  helper.display({
    id: "state",
    cell: ({ row }) => (
      <span className="flex justify-center">
        <StateDot card={row.original} />
      </span>
    ),
  }),
  helper.accessor("requests", { id: "requests" }),
  helper.accessor("tokens", { id: "tokens", cell: ({ row }) => <Tokens topic={row.original} /> }),
  helper.accessor("cost_micros", { id: "cost", cell: ({ row }) => <Cost topic={row.original} /> }),
  helper.accessor("first_at", {
    id: "first_asked",
    cell: ({ row }) => <Moment at={row.original.first_at} />,
  }),
  helper.accessor("asked_at", { id: "last_asked", cell: ({ row }) => <Moment at={row.original.asked_at} /> }),
]);

const COLUMNS = ["title", "state", "requests", "tokens", "cost", "first_asked", "last_asked"] as const;

/** A phone has room for one column: the others are lines of the first, and sorting is in a list above. */
const wideOnly = (id: string) => (id === "title" ? "" : "max-sm:hidden");

/** The topics as a table, sorted by the header that is pressed. */
export function TopicsTable({
  topics,
  sort,
  ascending,
  onSort,
  onOpen,
}: {
  topics: RequestTopic[];
  sort: TopicSort;
  ascending: boolean;
  onSort: (sort: TopicSort) => void;
  onOpen: (topic: RequestTopic) => void;
}) {
  const t = useTranslations("allRequests");
  const cards = useTranslations("cards");
  const table = useTable({
    features,
    columns,
    data: topics,
    getRowId: (topic) => topic.id,
    manualSorting: true,
    state: { sorting: [{ id: sort, desc: !ascending }] },
  });
  return (
    <div className="overflow-x-auto rounded-xl border border-line">
      <table className="w-full border-collapse text-sm max-sm:table-fixed" data-testid="request-topics">
        <caption className="sr-only">{t("ways.topics")}</caption>
        <thead>
          {table.getHeaderGroups().map((group) => (
            <tr key={group.id} className="border-b border-line bg-surface max-sm:hidden">
              {group.headers.map((header) => {
                const id = COLUMNS.find((c) => c === header.column.id)!;
                const on = id === sort;
                const Arrow = on ? (ascending ? IconArrowUp : IconArrowDown) : IconArrowsSort;
                return (
                  <th
                    key={header.id}
                    scope="col"
                    className="whitespace-nowrap px-3 py-2 text-start text-xs font-medium text-muted"
                    aria-sort={on ? (ascending ? "ascending" : "descending") : undefined}
                  >
                    {id === "state" ? (
                      t("columns.state")
                    ) : (
                      <button
                        type="button"
                        className={`inline-flex cursor-pointer items-center gap-1 border-0 bg-transparent p-0 font-medium hover:text-ink ${on ? "text-ink" : "text-muted"}`}
                        onClick={() => onSort(id)}
                      >
                        {t(`columns.${id}`)}
                        <Arrow size={13} aria-hidden="true" className={on ? "" : "opacity-50"} />
                      </button>
                    )}
                  </th>
                );
              })}
            </tr>
          ))}
        </thead>
        <tbody>
          {table.getRowModel().rows.map((row) => (
            <tr
              key={row.id}
              data-testid="request-topic"
              // The name of the topic is the button; the whole line is where to click.
              className="cursor-pointer border-b border-line last:border-b-0 hover:bg-surface"
              onClick={() => onOpen(row.original)}
            >
              {row.getAllCells().map((cell) => (
                <td
                  key={cell.id}
                  className={`whitespace-nowrap px-3 py-2 align-middle text-muted tabular-nums ${wideOnly(cell.column.id)}`}
                >
                  {cell.column.id === "title" ? (
                    <button
                      type="button"
                      className="w-full cursor-pointer border-0 bg-transparent p-0 text-start"
                      aria-label={cards("openLabel", {
                        title: row.original.title,
                        state: cards(`state.${stateOf(row.original)}`),
                      })}
                      onClick={(e) => {
                        e.stopPropagation();
                        onOpen(row.original);
                      }}
                    >
                      <table.FlexRender cell={cell} />
                    </button>
                  ) : (
                    <table.FlexRender cell={cell} />
                  )}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
