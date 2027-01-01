"use client";

import { Switch } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useOffered } from "@/lib/access";
import { useTestedCode } from "@/lib/preferences";
import { Card } from "./ui";

/** Whether code Bragnan writes comes with its tests (ADR-0294). Nothing to choose where it is off for all. */
export function TestedCodeSettings() {
  const t = useTranslations("testedCode");
  const offered = useOffered("tested_code");
  const [on, setOn] = useTestedCode();
  if (!offered) return null;
  return (
    <Card id="tested-code" title={t("title")} intro={t("about")}>
      <div className="max-w-xl">
        <Switch
          label={t("label")}
          description={t("help")}
          checked={on}
          onChange={(e) => setOn(e.currentTarget.checked)}
          data-testid="tested-code-switch"
        />
      </div>
    </Card>
  );
}
