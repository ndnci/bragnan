"use client";

import { Progress } from "@mantine/core";
import { IconAlertTriangle, IconCircleCheck } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { careOf } from "@bragnan/client/pages";
import { useCan, useOffered } from "@/lib/access";
import { useHealth, useServerTerminal, useServerUse } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { share, toneOf, useSize } from "../panels/server/use";
import { OneTerminal } from "../panels/TerminalSettings";
import { ListSkeleton } from "../panels/ui";
import { Notice } from "../Notice";
import { Failed, ROW } from "./parts";

/** Between two readings of the machine: a page stays open for hours. */
const EVERY_MS = 10_000;

/** What the machine uses, and what the checks of Health found, for who runs the instance. */
export function ServerTile() {
  const t = useTranslations("pages.server");
  const tu = useTranslations("work.use");
  const format = useFormatter();
  const size = useSize();
  const mine = useCan("server");
  const read = useServerUse(EVERY_MS, mine);
  if (!mine) return <p className="m-0 text-sm text-muted">{t("notYours")}</p>;
  if (read.isError && !read.data) return <Failed error={read.error} />;
  const now = read.data;
  if (!now) return <ListSkeleton rows={3} />;
  const lines = [
    { name: tu("processor"), percent: now.cpu_percent, about: tu("processors", { count: now.processors }) },
    ...[
      { name: tu("memory"), used: now.memory_bytes, total: now.memory_total_bytes },
      { name: tu("disk"), used: now.disk_bytes, total: now.disk_total_bytes },
      ...now.gpus.map((g) => ({ name: g.name, used: g.memory_bytes, total: g.memory_total_bytes })),
    ].map(({ name, used, total }) => ({
      name,
      percent: share(used, total),
      about: tu("of", { used: size(used), total: size(total) }),
    })),
  ];
  return (
    <div className="flex flex-col gap-3">
      {lines.map(({ name, percent, about }, i) => {
        const said = format.number(percent / 100, { style: "percent", maximumFractionDigits: 0 });
        return (
          <div key={`${name}-${i}`} className="flex flex-col gap-1">
            <div className="flex items-baseline justify-between gap-2 text-sm">
              <span className="min-w-0 truncate">
                {name} <span className="text-xs text-muted">{about}</span>
              </span>
              <span className="font-semibold tabular-nums">{said}</span>
            </div>
            <Progress value={percent} color={toneOf(percent)} size="sm" aria-label={`${name}: ${said}`} />
          </div>
        );
      })}
      <Care />
    </div>
  );
}

/** How many checks need care, and the way to them. */
function Care() {
  const t = useTranslations("pages.server");
  const checks = useHealth().data?.checks;
  const openSettings = useUi((s) => s.openSettings);
  if (!checks) return null;
  const { count, critical } = careOf(checks);
  return (
    <button type="button" className={`${ROW} -mx-2`} onClick={() => openSettings("health")}>
      {count > 0 ? (
        <IconAlertTriangle
          size={17}
          className={`shrink-0 ${critical ? "text-danger" : "text-warn"}`}
          aria-hidden="true"
        />
      ) : (
        <IconCircleCheck size={17} className="shrink-0 text-ok" aria-hidden="true" />
      )}
      {count > 0 ? t("care", { count }) : t("good")}
    </button>
  );
}

/** A terminal of the server (ADR-0263), as in Administration: a code opens it each time. */
export function TerminalTile() {
  const t = useTranslations("pages.terminal");
  const mine = useCan("server");
  const offered = useOffered("server_terminal");
  if (!mine || !offered) return <p className="m-0 text-sm text-muted">{t(mine ? "off" : "notYours")}</p>;
  return <Opened />;
}

function Opened() {
  const tc = useTranslations();
  const about = useServerTerminal();
  if (about.isPending) return <ListSkeleton rows={3} />;
  if (!about.data) return <Notice>{errorMessage(about.error, tc)}</Notice>;
  return <OneTerminal about={about.data} fill />;
}
