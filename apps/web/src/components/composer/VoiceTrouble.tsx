"use client";

import { Button } from "@mantine/core";
import { IconMicrophone, IconRefresh } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCan } from "@/lib/access";
import { useUi } from "@/lib/store";
import { Explained } from "../Explain";
import { Notice } from "../Notice";
import type { Voice } from "./useVoice";

/**
 * Why nothing comes of the voice, in sight: a phone says nothing of a microphone that does not open, or of a
 * recognition that understands nothing.
 */
export function VoiceTrouble({
  voice: { note, stuck, kept },
  className,
}: {
  voice: Pick<Voice, "note" | "stuck" | "kept">;
  className?: string;
}) {
  const t = useTranslations("composer.voice");
  const tc = useTranslations("common");
  const th = useTranslations("health.checks.voice");
  const mayInstall = useCan("server");
  const openSettings = useUi((s) => s.openSettings);
  if (stuck)
    return (
      <Notice tone="warn" role="status" className={className} data-testid="voice-trouble">
        <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
          <span className="min-w-0 flex-[1_1_200px]">{t(stuck.why)}</span>
          {stuck.server && (
            <Explained info={t("serverInfo")}>
              <Button
                size="xs"
                leftSection={<IconMicrophone size={15} aria-hidden="true" />}
                onClick={stuck.server}
              >
                {t("server")}
              </Button>
            </Explained>
          )}
          {stuck.why === "device" && !stuck.server && mayInstall && (
            <Explained info={t("installInfo")}>
              <Button size="xs" variant="default" onClick={() => openSettings("server")}>
                {th("actionOff")}
              </Button>
            </Explained>
          )}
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
  if (kept)
    return (
      <Notice tone="warn" role="status" className={className} data-testid="voice-kept">
        <p className="m-0">{kept.why}</p>
        <p className="m-0 mt-1">{t(kept.safe ? "keptDevice" : "kept")}</p>
        {kept.words && <p className="m-0 mt-1 line-clamp-3 italic">{kept.words}</p>}
        <div className="mt-2 flex flex-wrap gap-2">
          <Explained info={t("retryInfo")}>
            <Button size="xs" leftSection={<IconRefresh size={15} aria-hidden="true" />} onClick={kept.retry}>
              {tc("retry")}
            </Button>
          </Explained>
          <Explained info={t(kept.words ? "leaveWordsInfo" : "leaveInfo")}>
            <Button size="xs" variant="default" onClick={kept.leave}>
              {t(kept.words ? "leaveWords" : "leave")}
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
