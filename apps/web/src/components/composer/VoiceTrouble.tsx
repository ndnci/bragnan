"use client";

import { Button } from "@mantine/core";
import { IconRefresh } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { Explained } from "../Explain";
import { Notice } from "../Notice";
import type { Voice } from "./useVoice";

/**
 * Why nothing comes of the voice, in sight: a phone says nothing of a microphone that does not open, or of a
 * recognition that understands nothing.
 */
export function VoiceTrouble({
  voice: { note, stuck },
  className,
}: {
  voice: Pick<Voice, "note" | "stuck">;
  className?: string;
}) {
  const t = useTranslations("composer.voice");
  if (stuck)
    return (
      <Notice tone="warn" role="status" className={className} data-testid="voice-trouble">
        <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
          <span className="min-w-0 flex-[1_1_200px]">{t(stuck.why)}</span>
          <Explained info={t("againInfo")}>
            <Button
              size="xs"
              variant="default"
              leftSection={<IconRefresh size={15} aria-hidden="true" />}
              onClick={stuck.again}
            >
              {t("again")}
            </Button>
          </Explained>
        </div>
      </Notice>
    );
  return note ? (
    <Notice tone="warn" role="status" className={className} data-testid="voice-trouble">
      {note}
    </Notice>
  ) : null;
}
