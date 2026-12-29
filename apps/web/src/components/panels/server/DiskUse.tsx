"use client";

import "@mantine/charts/styles.layer.css";
import "../../answer/views/views.css";
import { AreaChart } from "@mantine/charts";
import { Button } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconRefresh } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { InfoBadge, Explained } from "@/components/Explain";
import { useReadServerDisk, type ServerDisk } from "@/lib/api";
import { useRelativeTime } from "@/lib/time";
import { useNotify } from "../ui";

/** The colour of each kind, always the same whatever its place; the rest has none of its own. */
const COLORS: Record<string, string> = {
  files: "var(--chart-1)",
  database: "var(--chart-2)",
  backups: "var(--chart-3)",
  images: "var(--chart-4)",
  models: "var(--chart-5)",
  trash: "var(--chart-6)",
};
const colorOf = (kind: string) => COLORS[kind] ?? "var(--muted)";
/** Kinds whose name does not say it all. */
const EXPLAINED = new Set(["images", "rest"]);
/** Closer than this, somebody has to do something. */
const SOON = 30;

/** What takes the room of the disk, the last thirty days, and when it would be full (ADR-0150). */
export function DiskUse({ disk, size }: { disk: ServerDisk; size: (bytes: number) => string }) {
  const tips = useTranslations("tips");
  const t = useTranslations("work.disk");
  const format = useFormatter();
  const ago = useRelativeTime();
  const notify = useNotify();
  const again = useReadServerDisk();
  const last = disk.days.at(-1);
  const used = disk.parts.reduce((sum, p) => sum + p.bytes, 0);
  const full = disk.full_in_days;
  const day = (iso: string) =>
    format.dateTime(new Date(`${iso}T12:00:00Z`), { day: "numeric", month: "short", timeZone: "UTC" });
  return (
    <section
      aria-labelledby="disk-use"
      data-testid="disk-use"
      className="flex flex-col gap-3 rounded-xl border border-line bg-surface p-3"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4 id="disk-use" className="m-0 text-sm font-semibold">
          {t("title")}
        </h4>
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-xs text-muted" aria-live="polite">
            {disk.reading
              ? t("reading")
              : disk.read_at
                ? t("readAt", { ago: ago(disk.read_at) })
                : t("never")}
          </span>
          <Explained info={tips("measure")}>
            <Button
              size="compact-xs"
              variant="default"
              leftSection={<IconRefresh size={13} aria-hidden="true" />}
              loading={again.isPending || disk.reading}
              onClick={() => again.mutate(undefined, { onError: notify.error })}
            >
              {t("again")}
            </Button>
          </Explained>
        </div>
      </div>
      {full != null && full <= SOON && (
        <Alert variant="light" color="yellow">
          {t("soon", { count: full })}
        </Alert>
      )}
      {used > 0 && (
        <>
          <div className="flex h-3 gap-[2px] overflow-hidden rounded-full" aria-hidden="true">
            {disk.parts.map((p) => (
              <span
                key={p.kind}
                className="min-w-[3px]"
                style={{ flex: `${p.bytes} 0 0`, background: colorOf(p.kind) }}
              />
            ))}
          </div>
          <ul className="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(210px,1fr))] gap-x-4 gap-y-1.5 p-0 text-[13px]">
            {disk.parts.map((p) => (
              <li key={p.kind} className="flex items-center gap-2">
                <span
                  aria-hidden="true"
                  className="h-2.5 w-2.5 shrink-0 rounded-[3px]"
                  style={{ background: colorOf(p.kind) }}
                />
                <span className="min-w-0 flex-1">
                  {EXPLAINED.has(p.kind) ? (
                    <InfoBadge
                      variant="transparent"
                      color="gray"
                      px={0}
                      bd={0}
                      c="inherit"
                      fz="inherit"
                      fw="inherit"
                      tt="none"
                      lts={0}
                      info={t(`about.${p.kind}`)}
                    >
                      {t(`parts.${p.kind}`)}
                    </InfoBadge>
                  ) : (
                    t(`parts.${p.kind}`)
                  )}
                </span>
                <span className="whitespace-nowrap tabular-nums text-muted">{size(p.bytes)}</span>
              </li>
            ))}
          </ul>
          {!disk.parts.some((p) => p.kind === "images") && (
            <p className="m-0 text-xs text-muted">{t("noManager")}</p>
          )}
        </>
      )}
      {last && disk.days.length > 1 ? (
        <div className="flex flex-col gap-1.5">
          <div className="flex flex-wrap items-baseline justify-between gap-2 text-xs text-muted">
            <span>{t("month")}</span>
            {full != null && full > SOON && <span>{t("full", { count: full })}</span>}
          </div>
          <div
            dir="ltr"
            role="img"
            aria-label={t("chart", { from: size(disk.days[0]!.used_bytes), to: size(last.used_bytes) })}
          >
            <AreaChart
              h={130}
              data={disk.days.map((d) => ({ day: day(d.day), used: d.used_bytes }))}
              dataKey="day"
              series={[{ name: "used", label: t("used"), color: "var(--chart-1)" }]}
              valueFormatter={size}
              xAxisProps={{ interval: "equidistantPreserveStart", minTickGap: 24 }}
              yAxisProps={{ domain: [0, last.total_bytes], width: 64, tickCount: 3 }}
              curveType="monotone"
              fillOpacity={0.18}
              withDots={disk.days.length < 8}
              gridAxis="x"
              tickLine="none"
            />
          </div>
        </div>
      ) : (
        last && <p className="m-0 text-xs text-muted">{t("tomorrow")}</p>
      )}
    </section>
  );
}
