"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { IconMessagePlus, IconMessages, IconPencil, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { GuidanceButton } from "../panels/Guidance";

/** The topic the next message goes on with, after its card was opened, and the way out of it. */
export function TopicChip({ id, title, onLeave }: { id: string; title: string; onLeave: () => void }) {
  const t = useTranslations("cards.held");
  return (
    <span
      data-testid="topic-chip"
      className="inline-flex max-w-full items-center gap-1 rounded-full border border-accent py-0.5 ps-2.5 pe-1 text-xs text-accent"
    >
      <Tooltip label={t("about")} multiline maw={280} events={{ hover: true, focus: true, touch: true }}>
        <span className="inline-flex min-w-0 items-center gap-1">
          <IconMessages size={14} className="shrink-0" aria-hidden="true" />
          <span className="truncate" dir="auto">
            {t("label", { title })}
          </span>
        </span>
      </Tooltip>
      <GuidanceButton topic={id} title={title} />
      <Tooltip label={t("leave")} multiline maw={280}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={20}
          radius="xl"
          aria-label={t("leave")}
          onClick={onLeave}
        >
          <IconX size={12} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
    </span>
  );
}

/** The message in the composer is one already sent, that is being changed (ADR-0199). */
export function EditingChip({ onLeave }: { onLeave: () => void }) {
  const t = useTranslations("message");
  return (
    <span
      data-testid="editing-chip"
      className="inline-flex max-w-full items-center gap-1 rounded-full border border-accent py-0.5 ps-2.5 pe-1 text-xs text-accent"
    >
      <IconPencil size={14} className="shrink-0" aria-hidden="true" />
      <span className="truncate">{t("editing")}</span>
      <Tooltip label={t("editLeave")}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={20}
          radius="xl"
          aria-label={t("editLeave")}
          onClick={onLeave}
        >
          <IconX size={12} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
    </span>
  );
}

/** The next message starts a topic of its own, though a request is on screen (an idea was picked). */
export function NewTopicChip({ onLeave }: { onLeave: () => void }) {
  const t = useTranslations("composer");
  return (
    <span
      data-testid="new-topic-chip"
      className="inline-flex max-w-full items-center gap-1 rounded-full border border-accent py-0.5 ps-2.5 pe-1 text-xs text-accent"
    >
      <IconMessagePlus size={14} className="shrink-0" aria-hidden="true" />
      <span className="truncate">{t("newTopicActive")}</span>
      <Tooltip label={t("newTopicLeave")}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={20}
          radius="xl"
          aria-label={t("newTopicLeave")}
          onClick={onLeave}
        >
          <IconX size={12} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
    </span>
  );
}
