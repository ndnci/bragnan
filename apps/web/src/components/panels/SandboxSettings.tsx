"use client";

import { Badge, Switch } from "@mantine/core";
import { useTranslations } from "next-intl";
import { type SandboxFeatures, useSandboxSettings, useSetSandboxFeatures } from "@/lib/api";
import { Card, PanelSkeleton, useNotify } from "./ui";

type Feature = keyof SandboxFeatures;

/** Each feature, and what the sandbox's controller needs to offer it. */
const FEATURES: { id: Feature; needs: "network" | "browser" | "builds" }[] = [
  { id: "internet", needs: "network" },
  { id: "browser", needs: "browser" },
  { id: "app_builds", needs: "builds" },
];

/** Administration → Instance: the code sandbox's optional features, for everyone (ADR-0045). */
export function SandboxSettings() {
  const t = useTranslations("settings.sandbox");
  const settings = useSandboxSettings();
  const save = useSetSandboxFeatures();
  const notify = useNotify();
  if (!settings.data) return <PanelSkeleton />;
  const s = settings.data;
  if (!s.configured) {
    return (
      <Card id="sandbox-title" title={t("title")} intro={t("notConfigured")}>
        <p className="m-0 text-xs text-muted">{t("notConfiguredHow")}</p>
      </Card>
    );
  }
  const controller = s.controller ?? null;
  const change = (id: Feature, value: boolean) => {
    const next: SandboxFeatures = { ...s.features, [id]: value };
    // The browser reaches pages through the sandbox's internet access.
    if (id === "internet" && !value) next.browser = false;
    if (id === "browser" && value) next.internet = true;
    save.mutate(next, { onError: notify.error, onSuccess: () => notify.saved() });
  };
  const isolation = controller ? (
    <Badge variant="light" color={controller.isolation === "gvisor" ? "accent" : "yellow"}>
      {controller.isolation === "gvisor" ? t("gvisor") : t("container")}
    </Badge>
  ) : (
    <Badge variant="light" color="red">
      {t("unreachable")}
    </Badge>
  );
  return (
    <Card id="sandbox-title" title={t("title")} intro={t("intro")} actions={isolation}>
      <div className="flex flex-col gap-3">
        {FEATURES.map((f) => {
          const missing = controller !== null && !controller[f.needs];
          return (
            <Switch
              key={f.id}
              label={t(`${f.id}.label`)}
              description={missing ? t(`${f.id}.missing`) : t(`${f.id}.hint`)}
              checked={s.features[f.id]}
              disabled={save.isPending || (missing && !s.features[f.id])}
              onChange={(e) => change(f.id, e.currentTarget.checked)}
            />
          );
        })}
        {!s.chosen && <p className="m-0 text-xs text-muted">{t("initial")}</p>}
      </div>
    </Card>
  );
}
