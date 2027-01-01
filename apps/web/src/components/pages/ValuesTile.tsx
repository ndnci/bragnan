"use client";

import { useTranslations } from "next-intl";
import { Notice } from "../Notice";
import { usePageData, useWriteValue } from "./data";
import { ReadingOf } from "./Reading";
import { ValueInput } from "./ValueInput";

/** Data of the page, to read and to change: every widget that names it follows at once (ADR-0285). */
export function ValuesTile({ names }: { names: readonly string[] }) {
  const t = useTranslations("pages.data");
  const write = useWriteValue();
  const { values, change } = usePageData();
  return (
    <div className="flex flex-col gap-3.5 pt-0.5">
      {names.map((name) => {
        const v = values.find((x) => x.name === name);
        if (!v)
          return (
            <Notice key={name} tone="warn">
              {t("gone", { name })}
            </Notice>
          );
        const label = v.label ?? name;
        if (change && v.id && !v.source && v.access !== "see") {
          const { id } = v;
          return <ValueInput key={name} value={v} label={label} onChange={(worth) => change(id, worth)} />;
        }
        return (
          <div key={name}>
            <div className="flex items-baseline justify-between gap-3">
              <span className="min-w-0 text-sm text-muted" dir="auto">
                {label}
              </span>
              <span className="min-w-0 text-end text-[17px] font-medium tabular-nums" dir="auto">
                {write(v) ?? "–"}
              </span>
            </div>
            {v.problem && (
              <Notice tone="warn" className="mt-1.5">
                {t(`problem.${v.problem}`)}
              </Notice>
            )}
            {v.reading && <ReadingOf value={v} />}
          </div>
        );
      })}
    </div>
  );
}
