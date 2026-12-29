"use client";

import { Button } from "@mantine/core";
import { IconBellOff, IconBellRinging } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useNotify } from "./panels/ui";
import { useRemindNotification } from "@/lib/api";
import { useRelativeTime } from "@/lib/time";
import { Explained } from "./Explain";

/** When something that waits for the person is said again, and the button that stops it (ADR-0224). */
export function WaitingReminder({
  id,
  next,
  settled,
}: {
  id: string;
  next: string | null | undefined;
  /** It was decided since: there is nothing to take back. */
  settled: boolean;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("inbox.again");
  const ago = useRelativeTime();
  const notify = useNotify();
  const remind = useRemindNotification();
  // Stopped here: the way back stays on screen until the inbox is left.
  const [stopped, setStopped] = useState(false);
  if (settled || (!next && !stopped)) return null;
  const on = !!next;
  const Icon = on ? IconBellOff : IconBellRinging;
  return (
    <div className="mt-1 flex flex-wrap items-center gap-x-2 text-[11px] text-muted">
      <span>{on ? t("next", { when: ago(next) }) : t("stopped")}</span>
      <Explained info={tips(on ? "reminder.stop" : "reminder.start")}>
        <Button
          size="compact-xs"
          variant="subtle"
          leftSection={<Icon size={12} aria-hidden="true" />}
          loading={remind.isPending}
          onClick={() =>
            remind.mutate({ id, on: !on }, { onSuccess: () => setStopped(on), onError: notify.error })
          }
        >
          {t(on ? "stop" : "start")}
        </Button>
      </Explained>
    </div>
  );
}
