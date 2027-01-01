"use client";

import { Anchor, Button, Loader, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconAlertTriangle,
  IconCircleCheck,
  IconCircleX,
  IconFlask,
  IconPointFilled,
  IconStethoscope,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import {
  type ScienceKit,
  type ScienceKits,
  useInstallScienceKit,
  useRemoveScienceKit,
  useScienceKits,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { busy, cannotInstall, KIT_ICONS, ordered, workshopBlock } from "@/lib/kits";
import { licenseUrl } from "@/lib/licenses";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { DisabledReason, GuideLink } from "../Explain";
import { InstallKit } from "./InstallKit";
import { useSizes } from "./localModels/Rating";
import { Card, PanelSkeleton, useNotify } from "./ui";

const FITS = {
  good: { icon: IconCircleCheck, color: "text-ok" },
  tight: { icon: IconAlertTriangle, color: "text-warn" },
  no: { icon: IconCircleX, color: "text-danger" },
} as const;

/** Administration → Science kits (ADR-0100): software installed once, for everyone's workshop. */
export function KitsSettings() {
  const t = useTranslations("kits");
  const tAll = useTranslations();
  const kits = useScienceKits();

  if (kits.isPending) return <PanelSkeleton />;
  if (kits.isError) return <Alert color="red">{errorMessage(kits.error, tAll)}</Alert>;
  const v = kits.data;
  const installed = v.kits.filter((k) => k.state === "ready").length;
  return (
    <div className="flex flex-col gap-4">
      <Card id="kits" title={t("title")} intro={t("intro")}>
        <Workshop view={v} />
        <Machine view={v} />
        <p className="m-0 text-xs text-muted">{t("without")}</p>
        <p className="m-0 text-xs text-muted">{t("installed", { count: installed })}</p>
        <GuideLink page="docs/operations/kits" />
      </Card>
      <ul className="m-0 grid list-none grid-cols-1 gap-3 p-0 lg:grid-cols-2" aria-label={t("list")}>
        {ordered(v.kits).map((k) => (
          <Kit key={k.id} view={v} kit={k} />
        ))}
      </ul>
    </div>
  );
}

/** What the workshop lacks before kits can go in it, and where to fix it. */
function Workshop({ view }: { view: ScienceKits }) {
  const t = useTranslations("kits.workshop");
  const openSettings = useUi((s) => s.openSettings);
  const block = workshopBlock(view);
  if (!block) return null;
  return (
    <Alert color={block === "image" ? "blue" : "yellow"} title={t(`${block}Title`)}>
      <div className="flex flex-col items-start gap-2 text-xs">
        <span role={block === "image" ? "status" : undefined}>{t(block)}</span>
        {block === "off" && (
          <Button size="compact-sm" onClick={() => openSettings("instance")}>
            {t("open")}
          </Button>
        )}
      </div>
    </Alert>
  );
}

/** What the server offers kits: free disk, the memory of one workshop, its processor. */
function Machine({ view }: { view: ScienceKits }) {
  const t = useTranslations("kits.machine");
  const { gb, bytes } = useSizes();
  const items = [
    ["disk", view.free_bytes == null ? t("unknown") : bytes(view.free_bytes)],
    ["memory", view.workshop.memory_mb == null ? t("unknown") : gb(view.workshop.memory_mb)],
    ["processor", view.processor === "aarch64" ? "ARM (aarch64)" : view.processor],
  ] as const;
  return (
    <dl className="m-0 grid grid-cols-1 gap-2 sm:grid-cols-3" data-testid="kits-machine">
      {items.map(([key, value]) => (
        <div key={key} className="rounded-xl bg-surface px-3 py-2">
          <dt className="text-[11px] text-muted">{t(key)}</dt>
          <dd className="m-0 text-sm font-medium break-words">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

function Kit({ view, kit }: { view: ScienceKits; kit: ScienceKit }) {
  const t = useTranslations("kits");
  const { gb } = useSizes();
  const install = useInstallScienceKit();
  const sure = useSure();
  const remove = useRemoveScienceKit();
  const notify = useNotify();
  const [shown, setShown] = useState(false);
  const Icon = KIT_ICONS[kit.id] ?? IconFlask;
  const name = t(`names.${kit.id}`);
  const why = cannotInstall(view, kit);
  const working = busy(kit) || install.isPending || remove.isPending;
  const here = kit.state === "ready" || kit.state === "failed";

  const ask = () =>
    void sure("kit", { name, download: gb(kit.download_mb), disk: gb(kit.disk_mb) }, () =>
      install.mutate(kit.id, { onSuccess: () => setShown(true), onError: notify.error }),
    );
  const uninstall = async () => {
    const asked = { message: t("removeConfirm", { name }), confirmLabel: t("remove", { name }) };
    if (await confirmAction(asked)) remove.mutate(kit.id, { onError: notify.error });
  };

  return (
    <li
      className="flex flex-col gap-3 rounded-2xl border border-line bg-bg p-4"
      data-kit={kit.id}
      aria-labelledby={`kit-${kit.id}`}
    >
      <div className="flex items-start gap-3">
        <Icon size={26} stroke={1.6} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <div className="flex flex-wrap items-center gap-2">
            <h4 id={`kit-${kit.id}`} className="m-0 text-sm font-semibold">
              {name}
            </h4>
            {/* Not measured yet, a kit only shows that it cannot exist here. */}
            {(!workshopBlock(view) || kit.fit === "no") && <Fit kit={kit} />}
          </div>
          <p className="m-0 text-xs text-muted">{t(`about.${kit.id}`)}</p>
        </div>
      </div>

      {kit.medical && (
        <Alert
          color="yellow"
          icon={<IconStethoscope size={16} aria-hidden="true" />}
          p="xs"
          title={t("medical.title")}
        >
          <span className="text-xs">{t("medical.text")}</span>
        </Alert>
      )}

      <dl className="m-0 grid grid-cols-3 gap-2 text-xs">
        <div>
          <dt className="text-[11px] text-muted">{t("download")}</dt>
          <dd className="m-0">{gb(kit.download_mb)}</dd>
        </div>
        <div>
          <dt className="text-[11px] text-muted">{t("disk")}</dt>
          <dd className="m-0">{gb(kit.bytes != null ? kit.bytes / 2 ** 20 : kit.disk_mb)}</dd>
        </div>
        <div>
          <dt className="text-[11px] text-muted">{t("memory")}</dt>
          <dd className="m-0">{gb(kit.memory_mb)}</dd>
        </div>
      </dl>
      <p className="m-0 text-[11px] text-muted">
        {t("licenses")}{" "}
        {kit.licenses.map((l, i) => (
          <span key={l}>
            {i > 0 && ", "}
            {l.startsWith("LicenseRef-") ? (
              l.slice("LicenseRef-".length)
            ) : (
              <Anchor href={licenseUrl(l)} target="_blank" rel="noreferrer" size="11px">
                {l}
              </Anchor>
            )}
          </span>
        ))}
        {" · "}
        {t("skills", { count: kit.skills.length })}
      </p>

      <State kit={kit} />
      <InstallKit kit={kit} opened={shown} onClose={() => setShown(false)} onRetry={ask} />

      <div className="flex flex-wrap items-center gap-2">
        {(kit.state === "waiting" || kit.state === "installing" || (kit.state === "failed" && kit.said)) && (
          <Button size="compact-sm" variant="default" onClick={() => setShown(true)}>
            {t("window.open")}
          </Button>
        )}
        {!kit.state && (
          <DisabledReason reason={why ? t(`why.${why}`) : null}>
            <Button
              size="compact-sm"
              disabled={Boolean(why) || working}
              loading={install.isPending}
              onClick={ask}
            >
              {t("install")}
            </Button>
          </DisabledReason>
        )}
        {(kit.update || kit.state === "failed") && (
          <DisabledReason reason={why ? t(`why.${why}`) : null}>
            <Button
              size="compact-sm"
              disabled={Boolean(why) || working}
              loading={install.isPending}
              onClick={ask}
            >
              {kit.state === "failed" ? t("retry") : t("update", { version: kit.version })}
            </Button>
          </DisabledReason>
        )}
        {here && (
          <Button
            size="compact-sm"
            variant="default"
            // Installed or failed: nothing is under way but what this screen just asked.
            disabled={install.isPending}
            loading={remove.isPending}
            onClick={() => void uninstall()}
          >
            {t("remove", { name })}
          </Button>
        )}
      </div>
    </li>
  );
}

/** Green, orange or red: how well the kit fits on this server, and why on hover, focus or touch. */
function Fit({ kit }: { kit: ScienceKit }) {
  const t = useTranslations("kits");
  const { icon: Icon, color } = FITS[kit.fit];
  const reasons = kit.reasons.map((r) => t(`reasons.${r}`));
  return (
    <Tooltip
      multiline
      w="max-content"
      maw={300}
      events={{ hover: true, focus: true, touch: true }}
      label={
        <span className="flex flex-col gap-1">
          <b>{t(`fit.${kit.fit}`)}</b>
          {reasons.map((r) => (
            <span key={r}>{r}</span>
          ))}
        </span>
      }
    >
      <span
        role="img"
        tabIndex={0}
        aria-label={[t(`fit.${kit.fit}`), ...reasons].join(" ")}
        data-fit={kit.fit}
        className={`inline-flex items-center gap-1 text-[11px] ${color}`}
      >
        <Icon size={16} stroke={1.8} aria-hidden="true" />
        {t(`fit.${kit.fit}`)}
      </span>
    </Tooltip>
  );
}

/** Where the kit stands: installed with its version, being worked on, or why it failed. */
function State({ kit }: { kit: ScienceKit }) {
  const t = useTranslations("kits.state");
  if (!kit.state) return null;
  if (kit.state === "failed")
    return (
      <Alert
        color="red"
        p="xs"
        title={kit.installed_version ? t("failedKept", { version: kit.installed_version }) : t("failed")}
      >
        <span className="text-xs break-words whitespace-pre-wrap">{kit.error}</span>
      </Alert>
    );
  if (kit.state === "ready")
    return (
      <p className="m-0 flex items-center gap-1 text-xs text-ok">
        <IconPointFilled size={14} aria-hidden="true" />
        {kit.update
          ? t("readyOld", { version: kit.installed_version ?? "", latest: kit.version })
          : t("ready", { version: kit.installed_version ?? kit.version })}
      </p>
    );
  return (
    <p className="m-0 flex items-center gap-2 text-xs" role="status">
      <Loader size={14} aria-hidden="true" />
      {t(kit.state)}
    </p>
  );
}
