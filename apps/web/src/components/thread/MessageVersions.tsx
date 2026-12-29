"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { IconChevronLeft, IconChevronRight } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useShowVersion, useVersions } from "@/lib/versions";

/** Which version of a message is on screen, and the way to the others. Nothing when it has only one. */
export function MessageVersions({ runId }: { runId: string }) {
  const t = useTranslations("message");
  const versions = useVersions(runId);
  const show = useShowVersion();
  const at = versions.indexOf(runId);
  if (at < 0 || versions.length < 2) return null;
  const step = (way: "previous" | "next") => {
    const to = versions[at + (way === "next" ? 1 : -1)];
    const Arrow = way === "next" ? IconChevronRight : IconChevronLeft;
    const label = t(way === "next" ? "nextVersion" : "previousVersion");
    return (
      <Tooltip label={label} disabled={!to}>
        <ActionIcon
          variant="subtle"
          color="gray"
          size={24}
          radius="xl"
          aria-label={label}
          // Which one it is, of how many, is written between the two.
          data-reason-shown
          disabled={!to || show.isPending}
          onClick={() => to && show.mutate(to)}
        >
          <Arrow size={15} className="request-flip" aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
    );
  };
  return (
    <span
      role="group"
      aria-label={t("versions")}
      className="asked-versions over-sky"
      data-testid="message-versions"
      data-no-picture
    >
      {step("previous")}
      <span className="tabular-nums" aria-live="polite">
        {t("version", { at: at + 1, count: versions.length })}
      </span>
      {step("next")}
    </span>
  );
}
