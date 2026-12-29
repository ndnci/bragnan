"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import {
  IconChevronLeft,
  IconChevronRight,
  IconChevronsLeft,
  IconChevronsRight,
  type Icon,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import type { Schemas } from "@bragnan/sdk";
import { topicWays, type Way } from "@bragnan/client/topic";
import { DisabledReason } from "../Explain";

type Topic = Schemas["TopicRequests"];
type OpenRequest = (request: Topic["requests"][number], way: Way) => void;

const ICONS: Record<Way, Icon> = {
  first: IconChevronsLeft,
  previous: IconChevronLeft,
  next: IconChevronRight,
  last: IconChevronsRight,
};

/** One way through the questions of a topic: off at its end, and it says so. */
export function TopicStep({
  topic,
  runId,
  way,
  onOpen,
  size = 26,
  autoFocus,
}: {
  topic: Topic;
  runId: string;
  way: Way;
  onOpen: OpenRequest;
  size?: number;
  /** The person came by it: it keeps the keyboard. */
  autoFocus?: boolean;
}) {
  const t = useTranslations("cards");
  const request = topicWays(topic.requests, runId)?.[way];
  const Arrow = ICONS[way];
  const none = way === "first" || way === "previous" ? t("noPrevious") : t("noNext");
  return (
    <DisabledReason reason={request ? null : none}>
      <Tooltip label={t(way)} disabled={!request}>
        <ActionIcon
          variant={size > 30 ? "default" : "subtle"}
          color="gray"
          size={size}
          radius="xl"
          aria-label={t(way)}
          disabled={!request}
          data-autofocus={autoFocus || undefined}
          onClick={() => request && onOpen(request, way)}
        >
          <Arrow size={size > 30 ? 22 : 16} className="request-flip" aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
    </DisabledReason>
  );
}

/** The topic of the request on screen, and the way to its other questions. */
export function TopicNav({
  topic,
  runId,
  onOpen,
  sides = false,
  arrivedBy,
}: {
  topic: Topic;
  runId: string;
  onOpen: OpenRequest;
  /** The previous and the next one are on each side of the page. */
  sides?: boolean;
  arrivedBy?: Way | null;
}) {
  const t = useTranslations("cards");
  const at = topic.requests.findIndex((r) => r.run_id === runId);
  if (at < 0 || topic.requests.length < 2) return null;
  const step = (way: Way) => (
    <TopicStep topic={topic} runId={runId} way={way} onOpen={onOpen} autoFocus={arrivedBy === way} />
  );
  return (
    <div
      role="group"
      aria-label={topic.title}
      data-testid="topic-nav"
      className="topic-nav flex max-w-full min-w-0 items-center gap-1 text-xs text-muted"
    >
      {step("first")}
      {!sides && step("previous")}
      <span className="topic-name truncate ps-0.5" dir="auto">
        {topic.title}
      </span>
      <span className="shrink-0 pe-0.5 tabular-nums">
        {t("position", { at: at + 1, count: topic.requests.length })}
      </span>
      {!sides && step("next")}
      {step("last")}
    </div>
  );
}
