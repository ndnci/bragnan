"use client";

import { NumberInput, Switch } from "@mantine/core";
import { useFormatter, useTranslations } from "next-intl";
import { GAUGE, GAUGE_LENGTH, GAUGE_PATH, gaugeLook, type Gauge } from "@bragnan/client/gauge";
import type { TileConfig } from "@bragnan/client/pages";
import type { Worth } from "@bragnan/client/values";
import type { Page } from "@/lib/pages";
import { Notice } from "../Notice";
import { usePageData, useWriteValue } from "./data";
import { FollowField } from "./FollowFields";

/** A number against what it should reach. `label`: said above it, when nothing else names it. */
export function GaugeOf({ gauge, value, label }: { gauge: Gauge; value: Worth; label?: string }) {
  const t = useTranslations("pages.data");
  const format = useFormatter();
  const write = useWriteValue();
  const { values } = usePageData();
  const look = gaugeLook(gauge, values);
  if (!look) return <Notice tone="warn">{t("gaugeWaits")}</Notice>;
  const said = (n: number) => write({ ...value, value: n }) ?? "";
  const share = format.number(look.reached, { style: "percent", maximumFractionDigits: 0 });
  return (
    <figure className="page-gauge" data-over={look.reached > 1 || undefined}>
      {label && (
        <figcaption className="text-sm text-muted" dir="auto">
          {label}
        </figcaption>
      )}
      <div className="page-gauge-ring">
        <svg viewBox={`0 0 ${GAUGE.width} ${GAUGE.height}`} aria-hidden="true">
          <path className="page-gauge-track" d={GAUGE_PATH} strokeWidth={GAUGE.stroke} />
          {look.full > 0 && (
            <path
              className="page-gauge-fill"
              d={GAUGE_PATH}
              strokeWidth={GAUGE.stroke}
              strokeDasharray={`${look.full * GAUGE_LENGTH} ${GAUGE_LENGTH * 2}`}
            />
          )}
        </svg>
        <span className="page-gauge-worth" dir="auto">
          {write(value) ?? "–"}
        </span>
      </div>
      <p className="m-0 text-center text-xs text-muted">{t("gaugeOf", { share, most: said(look.most) })}</p>
    </figure>
  );
}

/** Which of the numbers shown are drawn as a gauge, and what each should reach. */
export function GaugeFields({
  page,
  config,
  error,
  onChange,
}: {
  page: Page;
  config: TileConfig;
  error?: string;
  onChange: (gauges: Gauge[] | undefined) => void;
}) {
  const t = useTranslations("pages.data");
  const { values } = usePageData();
  const numbers = (config.values ?? []).flatMap(
    (name) => values.find((v) => v.name === name && v.kind === "number") ?? [],
  );
  const gauges = (config.gauges ?? []).filter((g) => config.values?.includes(g.value));
  const put = (name: string, gauge: Gauge | null) => {
    const others = gauges.filter((g) => g.value !== name);
    const all = gauge ? [...others, gauge] : others;
    onChange(all.length > 0 ? all : undefined);
  };
  if (numbers.length === 0) return null;
  return (
    <div className="flex flex-col gap-4">
      {numbers.map((v) => {
        const gauge = gauges.find((g) => g.value === v.name);
        const name = v.label ?? v.name;
        return (
          <div key={v.name} className="flex flex-col gap-3">
            <Switch
              label={t("gauge", { name })}
              description={t("gaugeAbout")}
              checked={!!gauge}
              onChange={(e) =>
                put(
                  v.name,
                  e.currentTarget.checked ? { value: v.name, most: v.shape.max ?? undefined } : null,
                )
              }
            />
            {gauge && (
              <div className="flex flex-col gap-3 rounded-xl border border-line p-3">
                <FollowField
                  page={page}
                  kind="number"
                  name={gauge.most_value}
                  error={error}
                  onChange={(most_value) =>
                    put(v.name, {
                      value: v.name,
                      least: gauge.least,
                      ...(most_value !== undefined ? { most_value } : { most: v.shape.max ?? undefined }),
                    })
                  }
                >
                  <NumberInput
                    label={t("gaugeMost")}
                    required
                    value={gauge.most ?? ""}
                    error={error}
                    onChange={(n) => put(v.name, { ...gauge, most: typeof n === "number" ? n : undefined })}
                  />
                </FollowField>
                <NumberInput
                  label={t("gaugeLeast")}
                  placeholder="0"
                  value={gauge.least ?? ""}
                  onChange={(n) => put(v.name, { ...gauge, least: typeof n === "number" ? n : undefined })}
                />
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
