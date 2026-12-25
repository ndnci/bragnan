"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { IconCheck, IconCopy } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { wholeQuestion } from "@/lib/api";
import { asWritten, copyText } from "@/lib/copyAnswer";
import { useCopying } from "./useCopying";

/** Copies what the person asked, whole, even where only its start is on screen. */
export function CopyAsked({ runId, question }: { runId: string; question: string }) {
  const t = useTranslations("answer.copy");
  const { state, run } = useCopying();
  const Icon = state === "done" ? IconCheck : IconCopy;
  return (
    <Tooltip label={t("asked")}>
      <ActionIcon
        className="copy-asked"
        variant="subtle"
        color="gray"
        size={32}
        radius="xl"
        aria-label={t("asked")}
        loading={state === "working"}
        data-no-picture
        onClick={() =>
          void run(async () => {
            await copyText(wholeQuestion(runId, question).then(asWritten));
            return "copied";
          })
        }
      >
        <Icon size={17} stroke={1.7} aria-hidden="true" />
      </ActionIcon>
    </Tooltip>
  );
}
