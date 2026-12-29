"use client";

import { IconWifiOff } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useEffect } from "react";
import { useOffline } from "@/lib/offline/device";
import { useOnline } from "@/lib/online";
import type { PanelId } from "@/lib/store";
import { EVERYDAY } from "./everyday";

/** In a window, what the line of the home screen says behind it: what is shown is a copy, or could not be kept. */
export function WithoutConnection({ panel }: { panel: PanelId }) {
  const t = useTranslations("maintenance");
  const format = useFormatter();
  const online = useOnline();
  const since = useOffline((s) => s.since);
  const missing = useOffline((s) => s.missing);
  // What the screen before could not show says nothing of this one.
  useEffect(() => useOffline.setState({ missing: false }), [panel]);
  if (online && since === null) return null;
  const partly = missing || since === null || !(panel in EVERYDAY);
  return (
    <div
      role="status"
      data-testid="panel-offline"
      className="mb-4 flex items-center gap-3 rounded-2xl border border-line bg-bg px-4 py-3 text-sm"
    >
      <IconWifiOff size={18} className="shrink-0 text-muted" aria-hidden="true" />
      <span className="min-w-0 flex-1">
        {partly
          ? t("notKept")
          : t(online ? "silentKept" : "offlineKept", {
              when: format.dateTime(since, { dateStyle: "medium", timeStyle: "short" }),
            })}
      </span>
    </div>
  );
}
