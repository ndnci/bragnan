"use client";

import { createColumnHelper, rowSortingFeature, tableFeatures, useTable } from "@tanstack/react-table";
import { IconArrowDown, IconArrowsSort, IconArrowUp } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import type { RequestTopic, TopicSort } from "@/lib/requests";
import { useRelativeTime } from "@/lib/time";
import { StateDot } from "../../requests/RequestCards";
import { stateOf } from "@bragnan/client/cards";

const features = tableFeatures({ rowSortingFeature });
const helper = createColumnHelper<typeof features, RequestTopic>();

function Moment({ at }: { at: string }) {
  const ago = useRelativeTime();
  return <time dateTime={at}>{ago(at)}</time>;
}

function State({ topic }: { topic: RequestTopic }) {
  const t = useTranslations("cards.state");
  return (
    <span className="inline-flex items-center gap-2">
      <StateDot card={topic} />
      {t(stateOf(topic))}
    </span>
  );
}

// The columns the server can sort by have its names; it does the sorting, over every page.
const columns = helper.columns([
  helper.accessor("title", {
    id: "title",
    cell: ({ row }) => (
      <span className="block max-w-[340px]">
        <span className="block truncate font-medium text-ink" dir="auto">
          {row.original.title}
        </span>
        <span className="block truncate text-xs text-muted" dir="auto">
          {row.original.question}
        </span>
      </span>
    ),
  }),
  helper.display({ id: "state", cell: ({ row }) => <State topic={row.original} /> }),
  helper.accessor("requests", { id: "requests" }),
  helper.accessor("first_at", {
    id: "first_asked",
    cell: ({ row }) => <Moment at={row.original.first_at} />,
  }),
  helper.accessor("asked_at", { id: "last_asked", cell: ({ row }) => <Moment at={row.original.asked_at} /> }),
]);

const COLUMNS = ["title", "state", "requests", "first_asked", "last_asked"] as const;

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
      <table className="w-full border-collapse text-sm" data-testid="request-topics">
        <caption className="sr-only">{t("ways.topics")}</caption>
        <thead>
          {table.getHeaderGroups().map((group) => (
            <tr key={group.id} className="border-b border-line bg-surface">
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
                  className="whitespace-nowrap px-3 py-2 align-middle text-muted tabular-nums"
                >
                  {cell.column.id === "title" ? (
                    <button
                      type="button"
                      className="cursor-pointer border-0 bg-transparent p-0 text-start"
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
