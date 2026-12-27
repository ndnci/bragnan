"use client";

import { useTranslations } from "next-intl";
import { useMe } from "@/lib/api";
import { GO_ON_TIMES, useGoOnAlone } from "@/lib/preferences";
import { Select } from "../Select";
import { Card } from "./ui";

/** How many times a request goes on by itself at a limit of the instance (ADR-0223), as far as it allows. */
export function GoOnAloneSettings() {
  const t = useTranslations("goOnAlone");
  const most = useMe().data?.go_on_alone_most ?? 0;
  const [times, setTimes] = useGoOnAlone();
  const allowed = GO_ON_TIMES.filter((n) => n <= most);
  const largest = GO_ON_TIMES[GO_ON_TIMES.length - 1];
  return (
    <Card id="go-on-alone" title={t("title")} intro={t("about")}>
      {most === 0 ? (
        <p className="m-0 text-sm text-muted">{t("forbidden")}</p>
      ) : (
        <Select
          className="max-w-xl"
          label={t("label")}
          description={most < largest! ? `${t("help")} ${t("capped", { count: most })}` : t("help")}
          value={String(Math.min(times, most))}
          onChange={(v) => v !== null && setTimes(Number(v))}
          allowDeselect={false}
          data={allowed.map((n) => ({
            value: String(n),
            label: n === 0 ? t("off") : t("times", { count: n }),
          }))}
          data-testid="go-on-alone"
        />
      )}
    </Card>
  );
}
