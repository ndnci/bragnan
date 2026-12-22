"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { IconTrash, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { usePrivateRequests } from "@/lib/api";
import { useFormatHours } from "@/lib/privateTime";
import type { Private } from "@/lib/requestLimits";
import { PrivateIcon } from "../PrivateIcon";

/**
 * The message goes to a private conversation (ADR-0118): what that means, the way out of it, and for the one
 * on screen, its end at once.
 */
export function PrivateChip({
  how,
  onLeave,
  onDelete,
}: {
  how: Private;
  onLeave: () => void;
  onDelete?: () => void;
}) {
  const t = useTranslations("private");
  const hours = usePrivateRequests().data?.hours;
  const time = useFormatHours();
  const about = `${t(`about.${how}`)} ${hours ? t("goes", { time: time(hours) }) : ""} ${t("limits")}`;
  return (
    <span
      data-testid="private-chip"
      className="inline-flex max-w-full items-center gap-1 rounded-full border border-accent py-0.5 ps-2.5 pe-1 text-xs text-accent"
    >
      <Tooltip label={about} multiline maw={320} events={{ hover: true, focus: true, touch: true }}>
        <span tabIndex={0} className="inline-flex min-w-0 items-center gap-1">
          <PrivateIcon how={how} size={14} className="shrink-0" />
          <span className="truncate">{t(`chip.${how}`)}</span>
          <span className="sr-only">: {about}</span>
        </span>
      </Tooltip>
      {onDelete && (
        <Tooltip label={t("deleteNow")}>
          <ActionIcon
            variant="subtle"
            color="red"
            size={20}
            radius="xl"
            aria-label={t("deleteNow")}
            onClick={onDelete}
          >
            <IconTrash size={12} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      )}
      <Tooltip label={t("leave")}>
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
