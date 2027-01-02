"use client";

import { useNow, useTranslations } from "next-intl";
import { yearsOf } from "@bragnan/client/memories";
import { useMemories } from "@/lib/api";
import { useTimeZone, zonedParts } from "@/lib/zoned";
import { Gallery } from "../answer/views/drawn";
import { Failed } from "./parts";
import { TileSkeleton } from "./Waiting";

/** The pictures taken on this day of earlier years, the last year first; those of the days around it when it has none. */
export function MemoriesTile() {
  const t = useTranslations("pages.memories");
  const tz = useTimeZone();
  const today = zonedParts(useNow({ updateInterval: 60_000 }), tz).date;
  const found = useMemories(today);
  if (found.isError && !found.data) return <Failed error={found.error} />;
  if (!found.data) return <TileSkeleton kind="memories" />;
  const { pictures, around } = found.data;
  if (pictures.length === 0) return <p className="m-0 text-sm text-muted">{t("none")}</p>;
  return (
    <div className="flex flex-col gap-4">
      {around && <p className="m-0 text-xs text-muted">{t("around")}</p>}
      {yearsOf(pictures, today).map(({ year, ago, files }) => (
        <section key={year}>
          <h3 className="m-0 mb-1.5 flex items-baseline gap-2 text-[13px] font-medium">
            {t("ago", { years: ago })}
            <span className="text-xs font-normal tabular-nums text-muted">{year}</span>
          </h3>
          <Gallery items={files.map((file) => ({ file }))} />
        </section>
      ))}
    </div>
  );
}
