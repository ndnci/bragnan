"use client";

import { Loader, SegmentedControl } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { useLocalModels, type LocalModelsStatus } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { firstView, LOCAL_USE_ICONS, LOCAL_USES } from "@/lib/localModels";
import { providerKeys } from "@/lib/queryKeys";
import { Catalog } from "./localModels/Catalog";
import { Installed } from "./localModels/Installed";
import { ServiceSettingsCard } from "./localModels/ModelSettings";
import { useSizes } from "./localModels/Rating";
import { ModelsPart } from "./server/ModelsPart";
import { Card, PanelSkeleton } from "./ui";

const VIEWS = ["installed", "catalog", "service"] as const;
type View = (typeof VIEWS)[number];

/** Administration → Local models (ADR-0087): models that run on this server, for everyone here. */
export function LocalModelsSettings() {
  const t = useTranslations("settings.localModels");
  const tAll = useTranslations();
  const models = useLocalModels();
  const status = models.data?.status;
  const [chosen, setChosen] = useState<View | null>(null);
  useFreshProvider(status?.installed.length);

  if (models.isPending) return <PanelSkeleton />;
  if (models.isError) return <Alert color="red">{errorMessage(models.error, tAll)}</Alert>;
  const view = models.data;
  if (!view.installed) return <NotInstalled catalog={view.catalog} />;
  if (!status)
    return (
      <Card id="local-models" title={t("title")} intro={t("intro")} actions={<ModelsPart installed />}>
        <p className="m-0 flex items-center gap-2 text-sm" role="status">
          <Loader size={16} aria-hidden="true" />
          {t("starting")}
        </p>
      </Card>
    );
  const shown = chosen ?? firstView(status);
  // Once open, only a click changes the view: a download asked from the catalog stays there.
  if (chosen === null) setChosen(shown);
  return (
    <div className="flex flex-col gap-4">
      <Card id="local-models" title={t("title")} intro={t("intro")} actions={<ModelsPart installed />}>
        <MachineSummary status={status} />
        <SegmentedControl
          data-views
          value={shown}
          onChange={(v) => setChosen(VIEWS.find((x) => x === v) ?? null)}
          aria-label={t("title")}
          data={VIEWS.map((v) => ({ value: v, label: t(`views.${v}`) }))}
        />
      </Card>
      {shown === "installed" && <Installed view={view} status={status} />}
      {shown === "catalog" && <Catalog status={status} size={view.catalog} />}
      {shown === "service" && <ServiceSettingsCard status={status} />}
    </div>
  );
}

/** Once a download ends, the provider these models make up has one more: the lists that name it follow. */
function useFreshProvider(installed: number | undefined) {
  const qc = useQueryClient();
  const before = useRef(installed);
  useEffect(() => {
    if (before.current !== undefined && installed !== undefined && before.current !== installed)
      void qc.invalidateQueries({ queryKey: providerKeys.list });
    before.current = installed;
  }, [installed, qc]);
}

function MachineSummary({ status }: { status: LocalModelsStatus }) {
  const t = useTranslations("settings.localModels.machine");
  const { gb } = useSizes();
  const m = status.machine;
  return (
    <dl className="m-0 grid grid-cols-2 gap-2 sm:grid-cols-4" data-testid="local-models-machine">
      {(
        [
          ["memory", gb(m.memory_mb)],
          ["cores", String(m.cores)],
          ["gpu", m.gpu ? `${m.gpu} · ${gb(m.gpu_memory_mb)}` : t("noGpu")],
          ["disk", m.disk_free_mb == null ? t("unknown") : gb(m.disk_free_mb)],
        ] as const
      ).map(([key, value]) => (
        <div key={key} className="rounded-xl bg-surface px-3 py-2">
          <dt className="text-[11px] text-muted">{t(key)}</dt>
          <dd className="m-0 text-sm font-medium break-words">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/** What the part gives, before anybody installs it: nothing of it is on this server yet. */
function NotInstalled({ catalog }: { catalog: number }) {
  const t = useTranslations("settings.localModels");
  return (
    <Card id="local-models" title={t("title")} intro={t("intro")}>
      <p className="m-0 text-sm">{t("notInstalled", { count: catalog })}</p>
      <ul className="m-0 grid list-none grid-cols-1 gap-2 p-0 sm:grid-cols-2">
        {LOCAL_USES.map((u) => {
          const Icon = LOCAL_USE_ICONS[u];
          return (
            <li key={u} className="flex items-start gap-2.5 rounded-xl bg-surface px-3 py-2">
              <Icon size={18} stroke={1.7} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
              <span className="flex min-w-0 flex-col">
                <b className="text-sm">{t(`uses.${u}.name`)}</b>
                <span className="text-xs text-muted">{t(`uses.${u}.help`)}</span>
              </span>
            </li>
          );
        })}
      </ul>
      <p className="m-0 text-xs text-muted">{t("needs")}</p>
      <div>
        <ModelsPart installed={false} />
      </div>
    </Card>
  );
}
