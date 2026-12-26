"use client";

import { ActionIcon, Button, Switch, Tooltip } from "@mantine/core";
import { IconTrash, IconWorld } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  useBrowserSettings,
  useBrowserSites,
  useForgetBrowserSites,
  useSetBrowserSites,
  type BrowserSite,
} from "@/lib/api";
import { useRelativeTime } from "@/lib/time";
import { useSure } from "@/lib/useSure";
import { confirmAction } from "../Confirm";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

/** How many are in sight before the others are asked for. */
const FIRST = 5;

/**
 * The sites that remember the person in the assistant's browser (ADR-0152): whether they may, which ones do, and
 * forgetting one or all. Shown only when the instance offers the browser.
 */
export function BrowserSites() {
  const t = useTranslations("browserSites");
  const { data: browser } = useBrowserSettings();
  const { data, isPending } = useBrowserSites();
  const save = useSetBrowserSites();
  const notify = useNotify();
  if (!browser?.available) return null;
  const change = async (on: boolean) => {
    if (!on && data && data.sites.length > 0) {
      const asked = { message: t("offConfirm"), confirmLabel: t("off") };
      if (!(await confirmAction({ ...asked, danger: true }))) return;
    }
    save.mutate(on, { onSuccess: () => notify.saved(), onError: notify.error });
  };
  return (
    <Card id="browser-sites" title={t("title")} intro={t("intro")}>
      <Switch
        className="max-w-xl"
        label={t("keep")}
        description={t("keepHelp")}
        checked={data?.keep ?? true}
        disabled={isPending || save.isPending}
        onChange={(e) => void change(e.currentTarget.checked)}
        data-testid="browser-sites-switch"
      />
      {!data ? <ListSkeleton rows={2} /> : data.keep && <Sites sites={data.sites} />}
    </Card>
  );
}

function Sites({ sites }: { sites: BrowserSite[] }) {
  const t = useTranslations("browserSites");
  const ago = useRelativeTime();
  const notify = useNotify();
  const sure = useSure();
  const forget = useForgetBrowserSites();
  const [all, setAll] = useState(false);
  const busy = (id: string | null) => forget.isPending && forget.variables === id;
  const forgetAll = async () => {
    const asked = { message: t("forgetAllConfirm"), confirmLabel: t("forgetAll") };
    if (await confirmAction({ ...asked, danger: true })) forget.mutate(null, { onError: notify.error });
  };
  return (
    <div className="flex flex-col gap-2" data-testid="browser-sites">
      <div className="flex min-h-7 items-center justify-between gap-2">
        <h4 className="m-0 min-w-0 text-sm font-medium">{t("list")}</h4>
        {sites.length > 1 && (
          <Button
            size="compact-xs"
            variant="subtle"
            color="red"
            className="shrink-0"
            loading={busy(null)}
            onClick={() => void forgetAll()}
          >
            {t("forgetAll")}
          </Button>
        )}
      </div>
      {sites.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {(all ? sites : sites.slice(0, FIRST)).map((s) => (
            <li
              key={s.id}
              className="flex items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2"
            >
              <IconWorld size={18} stroke={1.6} className="shrink-0 text-muted" aria-hidden="true" />
              <div className="min-w-0 flex-1">
                <p className="m-0 text-sm [overflow-wrap:anywhere]">
                  <bdi>{s.site}</bdi>
                </p>
                <p className="m-0 text-xs text-muted">{t("used", { ago: ago(s.used_at) })}</p>
              </div>
              <Tooltip label={t("forget", { site: s.site })}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  aria-label={t("forget", { site: s.site })}
                  loading={busy(s.id)}
                  onClick={() =>
                    void sure("browserSite", { site: s.site }, () =>
                      forget.mutate(s.id, { onError: notify.error }),
                    )
                  }
                >
                  <IconTrash size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </li>
          ))}
        </ul>
      )}
      {sites.length > FIRST && !all && (
        <Button size="compact-sm" variant="subtle" className="-ms-2 self-start" onClick={() => setAll(true)}>
          {t("more", { count: sites.length })}
        </Button>
      )}
    </div>
  );
}
