"use client";

import { Button } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useTranslations } from "next-intl";
import { useCan } from "@/lib/access";
import { useFeatureRequests, useRequestFeature } from "@/lib/api";
import { useUi } from "@/lib/store";
import { useNotify } from "../ui";
import { Explained } from "../../Explain";

/** What an administrator sets up before anything can be trained: they open its settings, others ask them. */
export function Missing({
  feature,
  title,
  how,
  note,
}: {
  feature: "workshop" | "kit";
  title: string;
  how: string;
  /** Which kit, for the administrators. */
  note: string;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("training.missing");
  const admin = useCan("features");
  const openSettings = useUi((s) => s.openSettings);
  const requests = useFeatureRequests();
  const ask = useRequestFeature();
  const notify = useNotify();
  const sent = feature === "kit" ? note : "";
  // One request at a time for each feature: another kit asked before is answered first.
  const waiting = requests.data?.find((r) => r.feature === feature);
  return (
    <Alert color="yellow" title={title}>
      <div className="flex flex-col items-start gap-2 text-xs">
        {how}
        {admin ? (
          <Button size="compact-sm" onClick={() => openSettings(feature === "kit" ? "kits" : "instance")}>
            {t("open")}
          </Button>
        ) : waiting ? (
          <span role="status">{waiting.note === sent ? t("asked") : t("waiting")}</span>
        ) : (
          <Explained info={tips("askTurnOn")}>
            <Button
              size="compact-sm"
              loading={ask.isPending}
              onClick={() =>
                ask.mutate(
                  { feature, note: sent },
                  { onError: notify.error, onSuccess: () => notify.saved(t("asked")) },
                )
              }
            >
              {t("ask")}
            </Button>
          </Explained>
        )}
      </div>
    </Alert>
  );
}
