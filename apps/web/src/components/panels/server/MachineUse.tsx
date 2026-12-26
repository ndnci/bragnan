"use client";

import { Button, Progress } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconChevronDown, IconChevronUp, IconCpu } from "@tabler/icons-react";
import dynamic from "next/dynamic";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { InfoBadge } from "@/components/Explain";
import { useServerDisk, useServerUse, type ServerUse } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { Card, ListSkeleton } from "../ui";

const Trend = dynamic(() => import("@/components/answer/views/Trend").then((m) => m.Trend));
const DiskUse = dynamic(() => import("./DiskUse").then((m) => m.DiskUse));

/** Two minutes at one reading every two seconds. */
const KEPT = 60;

const toneOf = (percent: number) => (percent >= 90 ? "red" : percent >= 75 ? "yellow" : "accent");

/** Processors, memory, disk and graphics cards, read every two seconds while this is on screen. */
export function MachineUse() {
  const t = useTranslations("work.use");
  const tc = useTranslations();
  const read = useServerUse();
  const [all, setAll] = useState(false);
  const history = useHistory(read.data, read.dataUpdatedAt);
  const size = useSize();
  const disk = useServerDisk().data;

  if (read.isError) return <Alert color="red">{errorMessage(read.error, tc)}</Alert>;
  const now = read.data;
  return (
    <Card id="machine-use" title={t("title")} intro={t("intro")}>
      {!now ? (
        <ListSkeleton rows={2} />
      ) : (
        <>
          <div className="grid grid-cols-[repeat(auto-fit,minmax(190px,1fr))] gap-3">
            <Gauge
              name={t("processor")}
              percent={now.cpu_percent}
              detail={t("processors", { count: now.processors })}
              history={history.map((h) => h.cpu)}
            />
            <Gauge
              name={t("memory")}
              percent={share(now.memory_bytes, now.memory_total_bytes)}
              detail={t("of", { used: size(now.memory_bytes), total: size(now.memory_total_bytes) })}
              history={history.map((h) => h.memory)}
            />
            <Gauge
              name={t("disk")}
              percent={share(now.disk_bytes, now.disk_total_bytes)}
              detail={t("of", { used: size(now.disk_bytes), total: size(now.disk_total_bytes) })}
              history={disk?.days.map((d) => share(d.used_bytes, d.total_bytes))}
            />
            {now.gpus.map((gpu, i) => (
              <Gauge
                key={`${gpu.name}-${i}`}
                name={gpu.name}
                percent={gpu.percent}
                detail={t("of", { used: size(gpu.memory_bytes), total: size(gpu.memory_total_bytes) })}
              />
            ))}
          </div>
          {disk && <DiskUse disk={disk} size={size} />}
          {now.parts.length > 0 ? (
            <div>
              <Button
                size="xs"
                variant="default"
                leftSection={<IconCpu size={14} aria-hidden="true" />}
                rightSection={
                  all ? (
                    <IconChevronUp size={14} aria-hidden="true" />
                  ) : (
                    <IconChevronDown size={14} aria-hidden="true" />
                  )
                }
                aria-expanded={all}
                onClick={() => setAll(!all)}
              >
                {t("busiest")}
              </Button>
              {all && <Parts now={now} />}
            </div>
          ) : (
            <p className="m-0 text-xs text-muted">{t(now.by_manager ? "silent" : "noManager")}</p>
          )}
        </>
      )}
    </Card>
  );
}

const share = (used: number, total: number) => (total > 0 ? (used / total) * 100 : 0);

function useSize() {
  const format = useFormatter();
  return (bytes: number) =>
    bytes < 2 ** 30
      ? format.number(bytes / 2 ** 20, { style: "unit", unit: "megabyte", maximumFractionDigits: 0 })
      : format.number(bytes / 2 ** 30, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 });
}

/** The last readings; a new one is added while drawing, which costs no second pass. */
function useHistory(now: ServerUse | undefined, at: number) {
  const [kept, setKept] = useState<{ at: number; cpu: number; memory: number }[]>([]);
  if (now && at > (kept.at(-1)?.at ?? 0)) {
    const next = { at, cpu: now.cpu_percent, memory: share(now.memory_bytes, now.memory_total_bytes) };
    setKept([...kept.slice(1 - KEPT), next]);
  }
  return kept;
}

function Gauge({
  name,
  percent,
  detail,
  history,
}: {
  name: string;
  percent: number;
  detail: string;
  history?: number[];
}) {
  const format = useFormatter();
  const said = format.number(percent / 100, { style: "percent", maximumFractionDigits: 0 });
  return (
    <div className="flex min-w-0 flex-col gap-2 rounded-xl border border-line bg-surface p-3">
      <div className="flex items-baseline justify-between gap-2">
        <span className="min-w-0 truncate text-xs text-muted">{name}</span>
        <span className="text-lg font-semibold tabular-nums">{said}</span>
      </div>
      <Progress value={percent} color={toneOf(percent)} size="sm" aria-label={`${name}: ${said}`} />
      <span className="text-xs text-muted">{detail}</span>
      {/* The room is kept from the first reading, so that nothing moves when the line comes. */}
      {history && <div className="h-[34px]">{history.length > 1 && <Trend values={history} />}</div>}
    </div>
  );
}

function Parts({ now }: { now: ServerUse }) {
  const t = useTranslations("work.use");
  const format = useFormatter();
  const size = useSize();
  return (
    <div className="mt-3 overflow-x-auto rounded-xl border border-line">
      <table className="w-full border-collapse text-sm" data-testid="server-parts-use">
        <caption className="sr-only">{t("busiest")}</caption>
        <thead>
          <tr className="border-b border-line bg-surface">
            {(["part", "processor", "memory"] as const).map((c) => (
              <th key={c} scope="col" className="px-3 py-2 text-start text-xs font-medium text-muted">
                {t(c)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {now.parts.map((p) => (
            <tr key={`${p.of}-${p.name}`} className="border-b border-line last:border-b-0">
              <td className="px-3 py-2">
                <span className="flex flex-wrap items-center gap-2">
                  <span className="break-all font-medium text-ink">{p.name}</span>
                  {p.of !== "bragnan" && (
                    <InfoBadge size="sm" variant="light" color="gray" info={t(`whose.${p.of}Info`)}>
                      {t(`whose.${p.of}`)}
                    </InfoBadge>
                  )}
                </span>
              </td>
              <td className="whitespace-nowrap px-3 py-2 tabular-nums text-muted">
                {format.number(p.cpu_percent / 100, { style: "percent", maximumFractionDigits: 1 })}
              </td>
              <td className="whitespace-nowrap px-3 py-2 tabular-nums text-muted">{size(p.memory_bytes)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
