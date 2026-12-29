"use client";

import { Button } from "@mantine/core";
import { useTranslations } from "next-intl";
import { Alert } from "@/components/Alert";
import { can, offers, opens } from "@/lib/access";
import { useMe } from "@/lib/api";
import { useFeatureWords } from "@/lib/features";
import { settingsTabs } from "@/lib/settingsTabs";
import { useUi } from "@/lib/store";

/** In the place of a section somebody cannot open: their role does not cover it, or it is of a feature that is off. */
export function NotHere({ section }: { section: string }) {
  const t = useTranslations("settings.off");
  const tr = useTranslations("roles.notice");
  const { data: me } = useMe();
  const words = useFeatureWords();
  const openSettings = useUi((s) => s.openSettings);
  const feature = settingsTabs.find((tab) => tab.id === section)?.offered;
  if (!feature || !opens(me?.role, section) || offers(me, section))
    return <p className="m-0 text-sm text-muted">{tr("admin")}</p>;
  // Who can turn it on goes to its switch; everybody else asks for it.
  const admin = can(me?.role, "features");
  return (
    <Alert color="gray" title={t("title", { name: words(feature).name })} data-testid="feature-off">
      <div className="flex flex-col items-start gap-3">
        <p className="m-0 text-sm">{t(admin ? "admin" : "body")}</p>
        <Button size="xs" onClick={() => openSettings(admin ? "features" : "offered")}>
          {t("open")}
        </Button>
      </div>
    </Alert>
  );
}
