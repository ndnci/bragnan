"use client";

import { Button } from "@mantine/core";
import { useTranslations } from "next-intl";
import type { HomeDevices } from "@bragnan/client/home";
import { Explained } from "../Explain";
import { Notice } from "../Notice";
import { ApiProblem } from "../pages/Reading";

/** The systems of a home that gave nothing, each with the reason, and a button that asks them again. */
export function HubProblems({
  hubs,
  reading,
  onAgain,
}: {
  hubs: HomeDevices["hubs"];
  reading: boolean;
  onAgain: () => void;
}) {
  const t = useTranslations("pages.devices");
  const failed = hubs.filter((h) => h.problem);
  if (failed.length === 0) return null;
  return (
    <Notice tone="warn">
      <span className="flex flex-col items-start gap-1.5">
        {failed.map((h) => (
          <span key={h.number}>
            <ApiProblem code={h.problem!} api={h.name} />
          </span>
        ))}
        <Explained info={t("againHome")}>
          <Button size="compact-xs" variant="light" loading={reading} onClick={onAgain}>
            {t("again")}
          </Button>
        </Explained>
      </span>
    </Notice>
  );
}
