"use client";

import { Button, Loader, SegmentedControl, Switch, Textarea } from "@mantine/core";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  type SandboxFeatures,
  useSandboxSettings,
  useSetSandboxFeatures,
  useSetSandboxSites,
} from "@/lib/api";
import { DisabledReason, GuideLink, InfoBadge } from "../Explain";
import { Card, PanelSkeleton, useNotify } from "./ui";

type Feature = keyof SandboxFeatures;

/** Each feature, and what the sandbox's controller needs to offer it. */
const FEATURES: { id: Feature; needs: "network" | "browser" | "build_image" | "workshop_image" }[] = [
  { id: "internet", needs: "network" },
  { id: "browser", needs: "browser" },
  // These images are downloaded when the feature is turned on: their name is enough.
  { id: "app_builds", needs: "build_image" },
  { id: "workshop", needs: "workshop_image" },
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
        <GuideLink page="docs/operations/sandbox" />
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
    <InfoBadge
      info={controller.isolation === "gvisor" ? t("gvisorInfo") : t("containerInfo")}
      variant="light"
      color={controller.isolation === "gvisor" ? "accent" : "yellow"}
    >
      {controller.isolation === "gvisor" ? t("gvisor") : t("container")}
    </InfoBadge>
  ) : (
    <InfoBadge info={t("unreachableInfo")} variant="light" color="red">
      {t("unreachable")}
    </InfoBadge>
  );
  return (
    <Card id="sandbox-title" title={t("title")} intro={t("intro")} actions={isolation}>
      <div className="flex flex-col gap-3">
        {FEATURES.map((f) => {
          const missing = controller !== null && !controller[f.needs];
          const image =
            f.needs === "build_image" || f.needs === "workshop_image" ? controller?.[f.needs] : null;
          return (
            <div key={f.id} className="flex flex-col gap-1">
              <Switch
                label={t(`${f.id}.label`)}
                description={missing ? t(`${f.id}.missing`) : t(`${f.id}.hint`)}
                checked={s.features[f.id]}
                data-reason-shown
                disabled={save.isPending || (missing && !s.features[f.id])}
                onChange={(e) => change(f.id, e.currentTarget.checked)}
              />
              {(f.id === "app_builds" || f.id === "workshop") && s.features[f.id] && image && (
                <FeatureImage feature={f.id} state={image.state} error={image.error} />
              )}
            </div>
          );
        })}
        {controller !== null && FEATURES.some((f) => !controller[f.needs]) && (
          <GuideLink page="docs/operations/sandbox#settings" />
        )}
        {!s.chosen && <p className="m-0 text-xs text-muted">{t("initial")}</p>}
        {s.features.internet && (
          <Sites
            key={(s.sites ?? ["*all*"]).join("\n")}
            sites={s.sites ?? null}
            ceiling={controller?.sites ?? null}
          />
        )}
      </div>
    </Card>
  );
}

/** Where the image of a feature stands while the feature is on (ADR-0045). */
function FeatureImage({
  feature,
  state,
  error,
}: {
  feature: "app_builds" | "workshop";
  state: string;
  error?: string | null;
}) {
  const t = useTranslations(`settings.sandbox.${feature}`);
  if (state === "ready") {
    return (
      <p className="m-0 ps-12 text-xs text-muted" role="status">
        {t("ready")}
      </p>
    );
  }
  if (state === "failed") {
    return (
      <p className="m-0 ps-12 text-xs text-red-600" role="alert">
        {t("failed", { error: error ?? "" })}
      </p>
    );
  }
  return (
    <p className="m-0 flex items-center gap-2 ps-12 text-xs text-muted" role="status">
      <Loader size="xs" />
      {t("downloading")}
    </p>
  );
}

/** The sites programs and the browser may reach, inside what the sandbox allows (ADR-0045). */
function Sites({ sites, ceiling }: { sites: string[] | null; ceiling: string[] | null }) {
  const t = useTranslations("settings.sandbox.sites");
  const notify = useNotify();
  const save = useSetSandboxSites();
  const [only, setOnly] = useState(sites !== null);
  const [text, setText] = useState((sites ?? []).join("\n"));
  const [error, setError] = useState<string | null>(null);
  const list = text
    .split(/[\n,]/)
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  const submit = () => {
    setError(null);
    save.mutate(only ? list : null, {
      onSuccess: () => notify.saved(),
      onError: (e) => {
        const field = e instanceof ApiError ? e.fields.find((f) => f.field === "sites") : undefined;
        if (field?.code === "too_many") setError(t("tooMany"));
        else if (field) setError(t("invalid"));
        else notify.error(e);
      },
    });
  };
  return (
    <section className="flex flex-col gap-2 border-t border-line pt-3" aria-labelledby="sandbox-sites">
      <h3 id="sandbox-sites" className="m-0 text-sm font-semibold text-ink">
        {t("title")}
      </h3>
      <p className="m-0 text-xs text-muted">
        {ceiling && ceiling.length > 0 ? t("ceiling", { sites: ceiling.join(", ") }) : t("help")}
      </p>
      <SegmentedControl
        size="xs"
        className="self-start"
        value={only ? "only" : "all"}
        onChange={(v) => setOnly(v === "only")}
        data={[
          { value: "all", label: t("all") },
          { value: "only", label: t("only") },
        ]}
      />
      {only && (
        <Textarea
          size="xs"
          label={t("label")}
          description={t("format")}
          placeholder={"pypi.org\n*.github.com\nnas.lan:8080"}
          autosize
          minRows={3}
          maxRows={10}
          value={text}
          error={error}
          onChange={(e) => setText(e.currentTarget.value)}
        />
      )}
      <DisabledReason className="self-start" reason={only && list.length === 0 ? t("needs") : null}>
        <Button size="xs" loading={save.isPending} disabled={only && list.length === 0} onClick={submit}>
          {t("save")}
        </Button>
      </DisabledReason>
    </section>
  );
}
