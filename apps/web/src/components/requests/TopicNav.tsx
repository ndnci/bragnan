"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { IconChevronLeft, IconChevronRight, type Icon } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import type { Schemas } from "@bragnan/sdk";
import { DisabledReason } from "../Explain";

type Topic = Schemas["TopicRequests"];

/** The topic of the request on screen, and the way to the one before and the one after it. */
export function TopicNav({
  topic,
  runId,
  onOpen,
}: {
  topic: Topic;
  runId: string;
  onOpen: (request: Topic["requests"][number]) => void;
}) {
  const t = useTranslations("cards");
  const at = topic.requests.findIndex((r) => r.run_id === runId);
  if (at < 0 || topic.requests.length < 2) return null;
  const step = (to: number, label: string, none: string, Arrow: Icon) => {
    const request = topic.requests[to];
    return (
      <DisabledReason reason={request ? null : none}>
        <Tooltip label={label} disabled={!request}>
          <ActionIcon
            variant="subtle"
            color="gray"
            size={26}
            radius="xl"
            aria-label={label}
            disabled={!request}
            onClick={() => request && onOpen(request)}
          >
            <Arrow size={16} className="request-flip" aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      </DisabledReason>
    );
  };
  return (
    <div
      role="group"
      aria-label={topic.title}
      data-testid="topic-nav"
      className="flex max-w-full shrink-0 items-center gap-1.5 text-xs text-muted"
    >
      {step(at - 1, t("previous"), t("noPrevious"), IconChevronLeft)}
      <span className="truncate" dir="auto">
        {topic.title}
      </span>
      <span className="shrink-0 tabular-nums">
        {t("position", { at: at + 1, count: topic.requests.length })}
      </span>
      {step(at + 1, t("next"), t("noNext"), IconChevronRight)}
    </div>
  );
}
