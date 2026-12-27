"use client";

import { Switch } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useTranslations } from "next-intl";
import { useMe } from "@/lib/api";
import { useTogether } from "@/lib/preferences";
import { Card } from "./ui";

/** Whether the person's requests see each other, wait for one another and hand work over (ADR-0173). */
export function TogetherSettings() {
  const t = useTranslations("together.setting");
  const [on, setOn] = useTogether();
  const here = useMe().data?.features.includes("requests_together") ?? true;
  return (
    <Card id="together" title={t("title")} intro={t("about")}>
      <div className="flex max-w-xl flex-col gap-3">
        <Switch
          label={t("label")}
          description={t("help")}
          checked={on && here}
          disabled={!here}
          data-reason-shown
          onChange={(e) => setOn(e.currentTarget.checked)}
          data-testid="together-switch"
        />
        {!here && <Alert color="gray">{t("offHere")}</Alert>}
      </div>
    </Card>
  );
}
