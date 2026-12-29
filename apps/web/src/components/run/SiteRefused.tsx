"use client";

import { Button } from "@mantine/core";
import { IconRefresh, IconRouteAltLeft, IconSettings } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useCan } from "@/lib/access";
import { useUpdateWayOut, useWaysOut } from "@/lib/api";
import { useUi } from "@/lib/store";
import { ruleOf } from "@bragnan/client/waysOut";
import { useNotify } from "../panels/ui";
import { Explained } from "../Explain";

/** What meets a site that refuses. */
const READS = ["pages", "browser"] as const;

/**
 * Under an answer, a site that refused the address of the server (ADR-0137): the way out the person has and
 * does not use for this, or the screen where one is set up. Nothing is turned on without their press.
 */
export function SiteRefused({ site, onRetry }: { site: string; onRetry?: () => void }) {
  const tips = useTranslations("tips");
  const t = useTranslations("waysOut.refused");
  const notify = useNotify();
  const mayConnect = useCan("connect");
  const { data } = useWaysOut();
  const update = useUpdateWayOut();
  const openSettings = useUi((s) => s.openSettings);
  const [now, setNow] = useState<string | null>(null);
  if (!data) return null;
  // Theirs, and known to work: only the press is missing.
  const ready = data.ways.find((w) => !w.instance && w.status === "ok");
  const turnOn = (w: NonNullable<typeof ready>) =>
    update.mutate(
      {
        id: w.id,
        body: {
          enabled: true,
          uses: [...new Set([...w.uses, ...READS])],
          // One kept for some sites gets this one too; the others take it when a site refuses.
          ...(READS.some((u) => ruleOf(w, u) === "sites") ? { sites: [...new Set([...w.sites, site])] } : {}),
        },
      },
      { onSuccess: () => setNow(w.label), onError: notify.error },
    );
  return (
    <div
      role="group"
      aria-label={t("title", { site })}
      data-testid="site-refused"
      data-choose={now ? undefined : ""}
      className="flex w-full flex-col gap-2.5 rounded-2xl border border-line bg-surface px-4 py-3"
    >
      <p className="m-0 flex items-start gap-2 text-sm font-medium">
        <IconRouteAltLeft size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden="true" />
        <span className="[overflow-wrap:anywhere]">{t("title", { site })}</span>
      </p>
      <p className="m-0 text-xs text-muted" role={now ? "status" : undefined}>
        {now ? t("turnedOn", { name: now }) : t("about")}
      </p>
      <div className="flex flex-wrap gap-2">
        {now ? (
          onRetry && (
            <Button
              size="compact-sm"
              radius="xl"
              leftSection={<IconRefresh size={14} aria-hidden="true" />}
              onClick={onRetry}
            >
              {t("retry")}
            </Button>
          )
        ) : ready ? (
          <Explained info={tips("siteWay")}>
            <Button
              size="compact-sm"
              radius="xl"
              className="h-auto max-w-full py-1"
              styles={{ label: { whiteSpace: "normal", overflowWrap: "anywhere" } }}
              loading={update.isPending}
              onClick={() => turnOn(ready)}
            >
              {t("turnOn", { name: ready.label })}
            </Button>
          </Explained>
        ) : (
          mayConnect && (
            <Button
              size="compact-sm"
              radius="xl"
              leftSection={<IconSettings size={14} aria-hidden="true" />}
              onClick={() => openSettings("waysOut")}
            >
              {t("setUp")}
            </Button>
          )
        )}
      </div>
    </div>
  );
}
