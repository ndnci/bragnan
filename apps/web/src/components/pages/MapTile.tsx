"use client";

import { Button } from "@mantine/core";
import { IconCurrentLocation } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { pointsOf, type TileConfig } from "@bragnan/client/pages";
import { writeDay } from "@bragnan/client/values";
import { useWhere } from "@/lib/where";
import { MapOf } from "../answer/views/Map";
import { Explained } from "../Explain";
import { Notice } from "../Notice";
import { usePageData } from "./data";

/** Places of its own and of the data of the page, on the same map as in an answer (ADR-0280, ADR-0288). */
export function MapTile({ config }: { config: TileConfig }) {
  const t = useTranslations("pages.map");
  const tips = useTranslations("tips.pages");
  const locale = useLocale();
  const { values } = usePageData();
  const { at, state, ask } = useWhere(!!config.me);
  const points = pointsOf(config, values, (iso) => writeDay(iso, locale) ?? iso);
  const here = at ? { ...at, label: t("here") } : undefined;
  return (
    <div className="flex flex-col gap-2">
      {points.length > 0 || here ? (
        <MapOf points={points} way={config.way} here={here} />
      ) : (
        <p className="m-0 text-sm text-muted">{t("none")}</p>
      )}
      {(state === "asks" || state === "waits") && (
        <Explained info={tips("seeMe")}>
          <Button
            className="self-start"
            size="compact-sm"
            variant="light"
            loading={state === "waits"}
            leftSection={<IconCurrentLocation size={15} aria-hidden="true" />}
            onClick={ask}
          >
            {t("see")}
          </Button>
        </Explained>
      )}
      {(state === "refused" || state === "insecure" || state === "late") && (
        <Notice tone="warn">{t(state)}</Notice>
      )}
    </div>
  );
}
