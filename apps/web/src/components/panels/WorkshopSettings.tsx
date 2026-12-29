"use client";

import { ActionIcon, Button, Loader, Progress, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconBrandNpm,
  IconBrandPython,
  IconDeviceFloppy,
  IconHistory,
  IconPackage,
  IconRotate,
  IconTrash,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { confirmAction } from "@/components/Confirm";
import { useCan } from "@/lib/access";
import {
  type WorkshopPackage,
  type WorkshopSnapshot,
  type WorkshopSpace,
  type WorkshopWork,
  useFeatureRequests,
  useMe,
  useRequestFeature,
  useWorkOnWorkshop,
  useWorkshop,
  useWorkshopSpace,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { GuideLink, Explained } from "../Explain";
import { useSizes } from "./localModels/Rating";
import { Card, Empty, PanelSkeleton, useNotify } from "./ui";

const ICONS = { python: IconBrandPython, node: IconBrandNpm, system: IconPackage } as const;
const WORKS = ["uninstall", "snapshot", "restore", "reinstall", "reset"] as const;
/** A home that holds less than this holds no software: it was lost, or never used. */
const EMPTY_HOME = 1024 * 1024;

/** My Bragnan → Workshop (ADR-0090): the software the assistant installed, and what to do with it. */
export function WorkshopSettings() {
  const tips = useTranslations("tips");
  const t = useTranslations("workshop");
  const tAll = useTranslations();
  const workshop = useWorkshop();
  const w = workshop.data;
  const space = useWorkshopSpace(Boolean(w?.available && w.exists), w?.working ?? null);
  const ask = useWorkOnWorkshop();
  const notify = useNotify();

  if (workshop.isPending) return <PanelSkeleton />;
  if (workshop.isError) return <Alert color="red">{errorMessage(workshop.error, tAll)}</Alert>;
  if (!w) return null;
  const busy = Boolean(w.working) || ask.isPending;
  const work = (body: WorkshopWork) => ask.mutate(body, { onError: notify.error });
  const working = WORKS.find((x) => x === w.working);
  const lost = Boolean(space.data && space.data.used_bytes < EMPTY_HOME && w.packages.length > 0);

  return (
    <div className="flex flex-col gap-4">
      <Card id="workshop" title={t("title")} intro={t("intro")}>
        {!w.available && <TurnedOff />}
        {w.available && !w.exists && <Empty>{t("unused")}</Empty>}
        {working && (
          <p className="m-0 flex items-center gap-2 text-sm" role="status">
            <Loader size={16} aria-hidden="true" />
            {t(`working.${working}`)}
          </p>
        )}
        {w.error && !w.working && (
          <Alert color="red" title={t("failed")}>
            <span className="text-xs break-words whitespace-pre-wrap">{w.error}</span>
          </Alert>
        )}
        {w.available && w.exists && (
          <Space space={space.data} error={space.isError ? errorMessage(space.error, tAll) : null} />
        )}
        <p className="m-0 text-xs text-muted">{t("apart")}</p>
        <GuideLink page="docs/guide/workshop" />
      </Card>

      {w.exists && (
        <Card id="workshop-installed" title={t("installed")} intro={t("installedIntro")}>
          {lost && !w.working && (
            <Alert color="yellow" title={t("lost")}>
              <div className="flex flex-col items-start gap-2 text-xs">
                {t("lostHow")}
                <Explained info={tips("workshop.reinstall")}>
                  <Button size="compact-sm" disabled={busy} onClick={() => work({ action: "reinstall" })}>
                    {t("reinstall")}
                  </Button>
                </Explained>
              </div>
            </Alert>
          )}
          {w.packages.length === 0 ? (
            <Empty>{t("nothing")}</Empty>
          ) : (
            <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("installed")}>
              {w.packages.map((p) => (
                <Installed
                  key={`${p.source}/${p.name}`}
                  p={p}
                  busy={busy}
                  removable={w.available}
                  onUninstall={async () => {
                    const asked = {
                      message: t("uninstallConfirm", { name: p.name }),
                      confirmLabel: t("uninstall", { name: p.name }),
                    };
                    if (await confirmAction(asked))
                      work({ action: "uninstall", source: p.source, name: p.name });
                  }}
                />
              ))}
            </ul>
          )}
        </Card>
      )}

      {w.exists && w.available && (
        <Card
          id="workshop-snapshots"
          title={t("snapshots")}
          intro={t("snapshotsIntro")}
          actions={
            <Explained info={tips("workshop.save")}>
              <Button
                size="compact-sm"
                variant="default"
                disabled={busy}
                leftSection={<IconDeviceFloppy size={14} aria-hidden="true" />}
                onClick={() => work({ action: "snapshot" })}
              >
                {t("save")}
              </Button>
            </Explained>
          }
        >
          {space.data && space.data.snapshots.length === 0 && <Empty>{t("noSnapshot")}</Empty>}
          {space.data && space.data.snapshots.length > 0 && (
            <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("snapshots")}>
              {space.data.snapshots.map((s) => (
                <Saved
                  key={s.name}
                  s={s}
                  busy={busy}
                  onRestore={async (when) => {
                    const asked = {
                      message: t("restoreConfirm", { when }),
                      confirmLabel: t("restore"),
                    };
                    if (await confirmAction(asked)) work({ action: "restore", snapshot: s.name });
                  }}
                />
              ))}
            </ul>
          )}
        </Card>
      )}

      {w.exists && (
        <Card
          id="workshop-reset"
          title={t("reset")}
          intro={t("resetIntro")}
          actions={
            <Button
              size="compact-sm"
              variant="default"
              color="red"
              disabled={busy}
              leftSection={<IconTrash size={14} aria-hidden="true" />}
              onClick={async () => {
                const asked = { message: t("resetConfirm"), confirmLabel: t("resetDo") };
                if (await confirmAction(asked)) work({ action: "reset" });
              }}
            >
              {t("resetDo")}
            </Button>
          }
        />
      )}
    </div>
  );
}

/** Nothing can be installed until an administrator turns the workshop on. */
function TurnedOff() {
  const t = useTranslations("workshop");
  const admin = useCan("features");
  const openSettings = useUi((s) => s.openSettings);
  const requests = useFeatureRequests();
  const ask = useRequestFeature();
  const notify = useNotify();
  const format = useFormatter();
  const asked = admin ? undefined : requests.data?.find((r) => r.feature === "workshop");
  return (
    <div className="flex flex-col items-start gap-2">
      <p className="m-0 text-sm">{admin ? t("offAdmin") : t("off")}</p>
      {!admin && asked && (
        <p className="m-0 text-xs text-muted" role="status">
          {t("askedOn", { when: format.dateTime(new Date(asked.created_at), { dateStyle: "medium" }) })}
        </p>
      )}
      {!admin && requests.data && !asked && (
        <Button
          size="compact-sm"
          loading={ask.isPending}
          onClick={() =>
            ask.mutate(
              { feature: "workshop", note: "" },
              { onError: notify.error, onSuccess: () => notify.saved(t("askSent")) },
            )
          }
        >
          {t("ask")}
        </Button>
      )}
      {admin && (
        <Button size="compact-sm" onClick={() => openSettings("instance")}>
          {t("turnOn")}
        </Button>
      )}
    </div>
  );
}

function Space({ space, error }: { space: WorkshopSpace | undefined; error: string | null }) {
  const t = useTranslations("workshop");
  const { bytes } = useSizes();
  if (error) return <Alert color="yellow">{error}</Alert>;
  if (!space) {
    return (
      <p className="m-0 flex items-center gap-2 text-xs text-muted" role="status">
        <Loader size="xs" aria-hidden="true" />
        {t("measuring")}
      </p>
    );
  }
  if (space.limit_bytes === 0) return null;
  const share = Math.min(100, (space.used_bytes / space.limit_bytes) * 100);
  return (
    <div className="flex flex-col gap-1.5">
      <p className="m-0 text-sm" id="workshop-space">
        {t("space", { used: bytes(space.used_bytes), limit: bytes(space.limit_bytes) })}
      </p>
      <Progress
        value={share}
        size="sm"
        color={share > 90 ? "red" : "accent"}
        aria-labelledby="workshop-space"
      />
    </div>
  );
}

function Row({
  icon,
  title,
  line,
  children,
}: {
  icon: ReactNode;
  title: string;
  line: ReactNode;
  children: ReactNode;
}) {
  return (
    <li className="flex items-center gap-3 rounded-xl bg-surface px-3 py-2">
      <span className="shrink-0 text-accent" aria-hidden="true">
        {icon}
      </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <b className="text-sm break-words">{title}</b>
        <span className="text-xs break-words text-muted">{line}</span>
      </span>
      {children}
    </li>
  );
}

function Installed({
  p,
  busy,
  removable,
  onUninstall,
}: {
  p: WorkshopPackage;
  busy: boolean;
  /** Nothing can be changed while the workshop is turned off: the screen says so above. */
  removable: boolean;
  onUninstall: () => void;
}) {
  const t = useTranslations("workshop");
  const format = useFormatter();
  const Icon = ICONS[p.source];
  const at = new Date(p.installed_at);
  return (
    <Row
      icon={<Icon size={18} stroke={1.7} />}
      title={p.spec}
      line={t("from", {
        source: t(`sources.${p.source}`),
        when: format.dateTime(at, { dateStyle: "medium", timeStyle: "short" }),
      })}
    >
      {removable && (
        <Tooltip label={t("uninstall", { name: p.name })}>
          <ActionIcon
            variant="subtle"
            color="red"
            disabled={busy}
            aria-label={t("uninstall", { name: p.name })}
            onClick={onUninstall}
          >
            <IconTrash size={16} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      )}
    </Row>
  );
}

function Saved({
  s,
  busy,
  onRestore,
}: {
  s: WorkshopSnapshot;
  busy: boolean;
  onRestore: (when: string) => void;
}) {
  const t = useTranslations("workshop");
  const format = useFormatter();
  const { bytes } = useSizes();
  const when = s.created_at
    ? format.dateTime(new Date(s.created_at), { dateStyle: "medium", timeStyle: "short" })
    : s.name;
  const why = s.before.length > 0 ? t("before", { names: s.before.join(", ") }) : t("asked");
  return (
    <Row
      icon={<IconHistory size={18} stroke={1.7} />}
      title={when}
      line={`${why} · ${t("packages", { count: s.packages })} · ${bytes(s.bytes)}`}
    >
      <Button
        size="compact-sm"
        variant="default"
        disabled={busy}
        leftSection={<IconRotate size={14} aria-hidden="true" />}
        aria-label={t("restoreOf", { when })}
        onClick={() => onRestore(when)}
      >
        {t("restore")}
      </Button>
    </Row>
  );
}
