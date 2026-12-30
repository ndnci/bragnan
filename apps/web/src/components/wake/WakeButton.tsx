"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { Popover } from "@/components/Popover";
import { IconEar, IconEarOff } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useWakePhrase } from "@/lib/api";
import { useUi } from "@/lib/store";
import { useWake } from "@/lib/wake";

/**
 * In the bar while this device is asked to listen for the phrase: whether the microphone is open is seen
 * from every screen, and one press closes it.
 */
export function WakeButton() {
  const t = useTranslations("wake");
  const [opened, setOpened] = useState(false);
  const { state, trouble, chosen, set, again } = useWake();
  const { data } = useWakePhrase();
  const openSettings = useUi((s) => s.openSettings);
  const phrase = data?.allowed ? data.phrase?.phrase : undefined;
  if (!chosen || !phrase) return null;
  const listens = state === "watching" || state === "resting" || state === "starting";
  const says = t(`state.${state === "off" ? "paused" : state}`, { phrase });
  return (
    <Popover
      opened={opened}
      onChange={setOpened}
      position="bottom-end"
      width={300}
      radius="lg"
      shadow="md"
      withinPortal
    >
      <Popover.Target>
        <Tooltip label={says}>
          <ActionIcon
            variant="default"
            size={40}
            radius="xl"
            aria-label={says}
            data-wake={state}
            onClick={() => setOpened((o) => !o)}
            className={`shrink-0 ${listens ? "text-accent" : state === "trouble" ? "text-warn" : "text-muted"}`}
          >
            {listens ? (
              <IconEar size={20} stroke={1.6} aria-hidden="true" />
            ) : (
              <IconEarOff size={20} stroke={1.6} aria-hidden="true" />
            )}
          </ActionIcon>
        </Tooltip>
      </Popover.Target>
      <Popover.Dropdown>
        <div className="flex flex-col gap-3">
          <p className="m-0 text-sm" role="status">
            {state === "trouble" && trouble ? t(`trouble.${trouble}`) : says}
          </p>
          <p className="m-0 text-xs text-muted">{t("onDevice")}</p>
          <div className="flex flex-wrap gap-2">
            {listens || state === "elsewhere" ? (
              <Button size="compact-sm" variant="default" onClick={() => set({ paused: true })}>
                {t("pause")}
              </Button>
            ) : (
              <Button size="compact-sm" onClick={again}>
                {t(state === "trouble" ? "tryAgain" : "resume")}
              </Button>
            )}
            <Button size="compact-sm" variant="subtle" onClick={() => openSettings("voice")}>
              {t("settings")}
            </Button>
          </div>
        </div>
      </Popover.Dropdown>
    </Popover>
  );
}
