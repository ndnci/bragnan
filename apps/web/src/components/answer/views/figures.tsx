"use client";

import { Progress as Bar, RingProgress, SemiCircleProgress } from "@mantine/core";
import { valueOf } from "@bragnan/client/formula";
import type { FactsView, ProgressItem, ProgressView, Stat, StatsView } from "@bragnan/client/views";
import { IconArrowDownRight, IconArrowUpRight } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import dynamic from "next/dynamic";
import { Frame, Line, toneInk, useAnswer, useWrite } from "./parts";

const Trend = dynamic(() => import("./Trend").then((m) => m.Trend), { ssr: false });

/** Key figures, side by side. */
export function Stats({ title, items }: StatsView) {
  return (
    <Frame title={title} bare>
      <ul className="view-tiles">
        {items.map((item, i) => (
          <li key={i}>
            <Figure item={item} />
          </li>
        ))}
      </ul>
    </Frame>
  );
}

function Figure({ item }: { item: Stat }) {
  const t = useTranslations("views");
  const { scope } = useAnswer();
  const write = useWrite();
  const value = valueOf(item.value, scope);
  const change = item.change === undefined ? null : valueOf(item.change, scope);
  const up = (change ?? 0) >= 0;
  const good = !item.better || !change ? null : up === (item.better === "up");
  const ChangeIcon = up ? IconArrowUpRight : IconArrowDownRight;
  return (
    <>
      <span className="text-xs text-muted">
        <Line>{item.label}</Line>
      </span>
      {/* What cannot be computed is a dash; words given as a value stay words. */}
      <span className="view-figure">
        {value !== null ? write(value, item) : /^\s*=/.test(String(item.value)) ? "–" : item.value}
      </span>
      {change !== null && (
        <span
          className="inline-flex items-center gap-0.5 text-xs font-medium tabular-nums"
          style={{ color: good === null ? "var(--muted)" : good ? "var(--ok)" : "var(--danger)" }}
        >
          <ChangeIcon size={14} aria-hidden="true" />
          <span className="sr-only">{t(up ? "up" : "down")} </span>
          {write(Math.abs(change), { unit: item.change_unit ?? item.unit })}
        </span>
      )}
      {item.trend && item.trend.length > 1 && <Trend values={item.trend} />}
      {item.note && (
        <span className="text-xs text-muted">
          <Line>{item.note}</Line>
        </span>
      )}
    </>
  );
}

/** How far something is: bars, rings or gauges. */
export function ProgressOf({ title, style = "bars", items }: ProgressView) {
  const { scope } = useAnswer();
  const write = useWrite();
  const t = useTranslations("views");
  const read = (item: ProgressItem) => {
    const value = valueOf(item.value, scope);
    const max = item.max === undefined ? 100 : valueOf(item.max, scope);
    const part = value === null || !max ? 0 : Math.min(100, Math.max(0, (value / max) * 100));
    const of = item.max !== undefined && max !== null && item.unit !== "%";
    const said = value === null ? "–" : write(value, item);
    return {
      part,
      color: toneInk[item.tone ?? "info"],
      said: of ? t("of", { value: said, max: write(max, item) }) : said,
    };
  };
  if (style === "bars")
    return (
      <Frame title={title}>
        <ul className="m-0 flex list-none flex-col gap-3 p-0">
          {items.map((item, i) => {
            const { part, color, said } = read(item);
            return (
              <li key={i} className="m-0">
                <div className="mb-1 flex items-baseline justify-between gap-3 text-sm">
                  <span>
                    <Line>{item.label}</Line>
                  </span>
                  <span className="shrink-0 text-muted tabular-nums">{said}</span>
                </div>
                <Bar value={part} color={color} size={8} radius="xl" aria-label={`${item.label}: ${said}`} />
              </li>
            );
          })}
        </ul>
      </Frame>
    );
  return (
    <Frame title={title}>
      <ul className="m-0 flex list-none flex-wrap justify-center gap-6 p-0">
        {items.map((item, i) => {
          const { part, color, said } = read(item);
          const label = <span className="block text-center text-sm font-semibold tabular-nums">{said}</span>;
          return (
            <li key={i} className="m-0 flex max-w-[180px] flex-col items-center gap-1 text-center text-sm">
              {style === "rings" ? (
                <RingProgress
                  size={112}
                  thickness={10}
                  roundCaps
                  label={label}
                  sections={[{ value: part, color }]}
                  transitionDuration={200}
                />
              ) : (
                <SemiCircleProgress
                  size={160}
                  thickness={14}
                  value={part}
                  filledSegmentColor={color}
                  label={label}
                  transitionDuration={200}
                />
              )}
              <Line>{item.label}</Line>
            </li>
          );
        })}
      </ul>
    </Frame>
  );
}

/** What is known of one thing, a line each. */
export function Facts({ title, items }: FactsView) {
  return (
    <Frame title={title}>
      <FactList items={items} />
    </Frame>
  );
}

export function FactList({ items }: { items: FactsView["items"] }) {
  return (
    <dl className="view-facts">
      {items.map((item, i) => (
        <div key={i}>
          <dt>
            <Line>{item.label}</Line>
          </dt>
          <dd>
            <Line>{item.value}</Line>
          </dd>
        </div>
      ))}
    </dl>
  );
}
