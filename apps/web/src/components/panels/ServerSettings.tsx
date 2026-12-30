"use client";

import { Badge, Button, Switch, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconDatabaseExport, IconDownload, IconPower, IconRefresh, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { Notice } from "@/components/Notice";
import { DisabledReason, InfoBadge, SubmitButton, Explained } from "@/components/Explain";
import { FormActions, FormModal } from "@/components/FormModal";
import {
  usePlatform,
  useServer,
  useSetAntivirus,
  useSetBackups,
  useSetPlatformServices,
  type ServerAction,
  type ServerInfo,
  type ServerStatus,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useSure } from "@/lib/useSure";
import { Command } from "../Copy";
import { OptionRows } from "./OptionsSettings";
import { InstanceBackups } from "./server/InstanceBackups";
import { PartMark } from "./server/PartMark";
import { RunningJob, useServerBusy } from "./server/RunningJob";
import { memoryOf, ServerActionModal } from "./server/ServerActionModal";
import { ServicesMemory } from "./server/ServicesMemory";
import { Card, PanelSkeleton, useNotify } from "./ui";

/** The installer of this server as a command: from any folder, by who owns the install. */
function installer(status: ServerStatus) {
  const { folder, folder_of_root } = status;
  if (!folder) return "./install.sh"; // An older manager does not say where it is.
  const path = `${folder}/install.sh`;
  const quoted = /^[\w./-]+$/.test(path) ? path : `'${path.replaceAll("'", "'\\''")}'`;
  return folder_of_root ? `sudo ${quoted}` : quoted;
}

/** Administration → Server (ADR-0063): the optional parts, the backups and the antivirus. */
export function ServerSettings() {
  const tc = useTranslations();
  const server = useServer();
  const platform = usePlatform();
  const busy = useServerBusy();
  const [action, setAction] = useState<ServerAction | null>(null);

  if (server.isPending) return <PanelSkeleton />;
  // A server that restarts does not answer for a moment: what was read last stays on screen.
  if (!server.data) return <Alert color="red">{errorMessage(server.error, tc)}</Alert>;
  const s = server.data;

  return (
    <div className="flex flex-col gap-4">
      <RunningJob last />
      <Parts server={s} onAction={setAction} busy={busy} platform={platform.data} />
      <ServicesMemory server={s} busy={busy} onPlatform={Boolean(platform.data?.platform)} />
      <Backups server={s} onAction={setAction} busy={busy} />
      <Restart server={s} onAction={setAction} busy={busy} onPlatform={Boolean(platform.data?.platform)} />
      <Antivirus server={s} />
      <ServerActionModal action={action} onChange={setAction} onClose={() => setAction(null)} />
    </div>
  );
}

function Parts({
  server,
  onAction,
  busy,
  platform,
}: {
  server: ServerInfo;
  onAction: (a: ServerAction) => void;
  /** The job that runs, and why nothing else can start. */
  busy: string | null;
  platform: ReturnType<typeof usePlatform>["data"];
}) {
  const t = useTranslations("server");
  const format = useFormatter();
  const notify = useNotify();
  const setServices = useSetPlatformServices();
  const gib = (bytes: number) =>
    format.number(bytes / 2 ** 30, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 });

  // On Coolify or Dokploy, the platform runs the optional services.
  if (!server.manager && platform?.platform) {
    const blocked = platform.services_blocked ?? (platform.connection ? null : "not_connected");
    return (
      <Card
        id="server-parts"
        title={t("parts.title")}
        intro={t("parts.onPlatform", { platform: platform.platform })}
      >
        <div className="flex flex-col gap-3">
          {(["antivirus", "voice", "models", "tunnels"] as const).map((part) => {
            // A template made before the models, or the tunnels, had a service of their own.
            const missing =
              (part === "models" && !platform.offers_models) ||
              (part === "tunnels" && !platform.offers_tunnels);
            const off = blocked ?? (missing ? "old_template" : null);
            return (
              <div key={part} className="flex items-start gap-3">
                <PartMark of={part} />
                <DisabledReason reason={off && t(`parts.blocked.${off}`)} className="flex">
                  <Switch
                    label={t(`parts.${part}.name`)}
                    description={t(`parts.${part}.what`)}
                    checked={platform.services[part] ?? false}
                    disabled={Boolean(off) || setServices.isPending}
                    onChange={(e) =>
                      setServices.mutate(
                        { ...platform.services, [part]: e.currentTarget.checked },
                        { onError: notify.error },
                      )
                    }
                  />
                </DisabledReason>
              </div>
            );
          })}
        </div>
      </Card>
    );
  }

  if (!server.manager || !server.status)
    return (
      <Card
        id="server-parts"
        title={t("parts.title")}
        intro={server.manager ? t("manager.silent") : t("manager.none")}
      >
        <Command>{server.manager ? "./install.sh status" : "./install.sh install --manager"}</Command>
        <ul className="m-0 mt-3 flex list-none flex-col gap-3 p-0">
          {(
            ["antivirus", "voice", "models", "sandbox", "relaynest", "search", "signal", "tunnels"] as const
          ).map((part) => (
            <li
              key={part}
              className="flex flex-wrap items-start justify-between gap-3 rounded-xl border border-line bg-surface p-3"
            >
              <div className="flex min-w-0 items-start gap-3 sm:flex-[1_1_280px]">
                <PartMark of={part} />
                <div className="flex min-w-0 flex-1 flex-col gap-1">
                  <b className="text-sm">{t(`parts.${part}.name`)}</b>
                  <span className="text-xs text-muted">{t(`parts.${part}.what`)}</span>
                  <Command>{`./install.sh component add ${part}`}</Command>
                </div>
              </div>
              <DisabledReason reason={t(server.manager ? "manager.notAnswering" : "manager.needed")}>
                <Button size="xs" leftSection={<IconDownload size={14} aria-hidden="true" />} disabled>
                  {t("parts.install")}
                </Button>
              </DisabledReason>
            </li>
          ))}
        </ul>
      </Card>
    );

  const st = server.status;
  return (
    <Card
      id="server-parts"
      title={t("parts.title")}
      intro={[
        t("parts.machine", {
          memory: gib(st.memory_bytes),
          free: gib(st.memory_available_bytes),
          disk: gib(st.disk_free_bytes),
        }),
        st.engine && t("parts.engine", { engine: st.engine }),
      ]
        .filter(Boolean)
        .join(" ")}
    >
      <ul className="m-0 flex list-none flex-col gap-3 p-0">
        {st.components.map((c) => {
          const noGvisor = c.component === "sandbox" && !c.installed && !st.gvisor;
          return (
            <li
              key={c.component}
              data-testid={`part-${c.component}`}
              className="flex flex-wrap items-start justify-between gap-3 rounded-xl border border-line bg-surface p-3"
            >
              <div className="flex min-w-0 items-start gap-3 sm:flex-[1_1_280px]">
                <PartMark of={c.component} />
                <div className="flex min-w-0 flex-1 flex-col gap-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <b className="text-sm">{t(`parts.${c.component}.name`)}</b>
                    {c.installed && (
                      <InfoBadge
                        size="sm"
                        variant="light"
                        color={c.running ? "green" : "yellow"}
                        info={t(c.running ? "parts.runningInfo" : "parts.stoppedInfo")}
                      >
                        {t(c.running ? "parts.running" : "parts.stopped")}
                      </InfoBadge>
                    )}
                  </div>
                  <span className="text-xs text-muted">{t(`parts.${c.component}.what`)}</span>
                  {!c.installed && (
                    <span className="text-xs text-muted">
                      {c.component === "models"
                        ? t("parts.models.needs")
                        : t("parts.needs", {
                            need: format.number(memoryOf[c.component], { style: "unit", unit: "gigabyte" }),
                          })}
                    </span>
                  )}
                  {noGvisor && (
                    <div className="mt-1 flex flex-col gap-1.5 text-xs">
                      <span>{t("parts.sandbox.noGvisor")}</span>
                      <Command>{`${installer(st)} component add sandbox --install-deps`}</Command>
                    </div>
                  )}
                </div>
              </div>
              <DisabledReason reason={busy ?? (noGvisor ? t("parts.sandbox.byCommand") : null)}>
                {c.installed ? (
                  <Button
                    size="xs"
                    variant="default"
                    color="red"
                    leftSection={<IconTrash size={14} />}
                    disabled={Boolean(busy)}
                    onClick={() => onAction({ kind: "uninstall", component: c.component })}
                  >
                    {t("parts.remove")}
                  </Button>
                ) : (
                  <Button
                    size="xs"
                    leftSection={<IconDownload size={14} />}
                    disabled={Boolean(busy) || noGvisor}
                    onClick={() => onAction({ kind: "install", component: c.component })}
                  >
                    {t("parts.install")}
                  </Button>
                )}
              </DisabledReason>
            </li>
          );
        })}
      </ul>
    </Card>
  );
}

function Backups({
  server,
  onAction,
  busy,
}: {
  server: ServerInfo;
  onAction: (a: ServerAction) => void;
  /** The job that runs, and why nothing else can start. */
  busy: string | null;
}) {
  const t = useTranslations("server.backups");
  const format = useFormatter();
  const notify = useNotify();
  const save = useSetBackups();
  const b = server.backups;
  const manager = Boolean(server.manager && server.status);
  const st = server.status;
  const kept = st?.backups_kept;
  const size = (n: number) =>
    n >= 2 ** 30
      ? format.number(n / 2 ** 30, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 })
      : format.number(n / 2 ** 20, { style: "unit", unit: "megabyte", maximumFractionDigits: 0 });
  const set = (next: { nightly?: boolean; by_host?: boolean }) =>
    save.mutate({ nightly: b.nightly, by_host: b.by_host, ...next }, { onError: notify.error });

  return (
    <Card
      id="server-backups"
      title={t("title")}
      intro={t("intro")}
      actions={
        manager && (
          <DisabledReason reason={busy}>
            <Button
              size="xs"
              leftSection={<IconDatabaseExport size={14} />}
              disabled={Boolean(busy)}
              onClick={() => onAction({ kind: "backup" })}
            >
              {t("now")}
            </Button>
          </DisabledReason>
        )
      }
    >
      <div className="flex flex-col gap-2 text-sm" role="status">
        {b.last_at ? (
          <p className="m-0">
            {t("last", {
              time: format.dateTime(new Date(b.last_at), { dateStyle: "medium", timeStyle: "short" }),
              size: size(b.last_bytes ?? 0),
            })}{" "}
            {t(b.last_encrypted ? "encrypted" : "plain")}
          </p>
        ) : (
          <p className="m-0">{t(b.by_host ? "byHostNone" : "never")}</p>
        )}
        {b.failed_at && (
          <Notice tone="warn">
            {t("failed", {
              time: format.dateTime(new Date(b.failed_at), { dateStyle: "medium", timeStyle: "short" }),
            })}
          </Notice>
        )}
        {!manager && (
          <div className="flex flex-wrap items-center gap-2 text-muted">
            {t("byHand")} <Command>./install.sh backup</Command>
          </div>
        )}
      </div>
      <div className="flex flex-col gap-3">
        <DisabledReason reason={manager ? null : t("nightlyNeedsManager")} className="flex">
          <Switch
            label={t("nightly")}
            description={t("nightlyHelp")}
            checked={b.nightly}
            disabled={!manager || save.isPending}
            onChange={(e) => set({ nightly: e.currentTarget.checked })}
          />
        </DisabledReason>
        <Switch
          label={t("byHost")}
          description={t("byHostHelp")}
          checked={b.by_host}
          disabled={save.isPending}
          onChange={(e) => set({ by_host: e.currentTarget.checked })}
        />
      </div>
      {st && (
        <InstanceBackups
          backups={st.backups ?? []}
          installer={installer(st)}
          folder={st.folder ?? ""}
          busy={busy}
          onAction={onAction}
        />
      )}
      {st && kept != null && (
        <p className="m-0 text-xs text-muted">
          {t("kept", { count: kept, days: st.backups_kept_days ?? 0, gb: st.backups_kept_gb ?? 0 })}
        </p>
      )}
      {manager && <OptionRows id="backups" />}
    </Card>
  );
}

/** Restarting Bragnan, or the machine it runs on: what is under way finishes first (ADR-0121). */
function Restart({
  server,
  onAction,
  busy,
  onPlatform,
}: {
  server: ServerInfo;
  onAction: (a: ServerAction) => void;
  /** The job that runs, and why nothing else can start. */
  busy: string | null;
  onPlatform: boolean;
}) {
  const t = useTranslations("server.restart");
  const st = server.status;
  const none = onPlatform ? t("onPlatform") : !server.manager ? t("needsManager") : !st ? t("silent") : busy;
  return (
    <Card id="server-restart" title={t("title")} intro={t("intro")}>
      <ul className="m-0 flex list-none flex-col gap-3 p-0">
        {(["restart", "reboot"] as const).map((kind) => {
          const reason = none ?? (kind === "reboot" && !st?.can_reboot ? t("rootless") : null);
          return (
            <li
              key={kind}
              className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-line bg-surface p-3"
            >
              <div className="flex min-w-0 flex-col gap-1 sm:flex-[1_1_280px]">
                <b className="text-sm">{t(`${kind}.name`)}</b>
                <span className="text-xs text-muted">{t(`${kind}.about`)}</span>
              </div>
              <DisabledReason reason={reason}>
                <Button
                  size="xs"
                  variant="default"
                  leftSection={
                    kind === "restart" ? (
                      <IconRefresh size={14} aria-hidden="true" />
                    ) : (
                      <IconPower size={14} aria-hidden="true" />
                    )
                  }
                  disabled={Boolean(reason)}
                  onClick={() => onAction({ kind })}
                >
                  {t(`${kind}.button`)}
                </Button>
              </DisabledReason>
            </li>
          );
        })}
      </ul>
      {!onPlatform && !server.manager && (
        <div className="flex flex-wrap items-center gap-2 text-sm text-muted">
          {t("byHand")} <Command>./install.sh restart</Command>
        </div>
      )}
    </Card>
  );
}

function Antivirus({ server }: { server: ServerInfo }) {
  const tips = useTranslations("tips");
  const t = useTranslations("server.antivirus");
  const notify = useNotify();
  const sure = useSure();
  const save = useSetAntivirus();
  const [open, setOpen] = useState(false);
  const a = server.antivirus;
  return (
    <Card
      id="server-antivirus"
      title={t("title")}
      intro={t("intro")}
      actions={
        <>
          {a.address && (
            <Button
              size="xs"
              variant="default"
              loading={save.isPending}
              onClick={() =>
                void sure("ownAddress", { address: a.address ?? "" }, () =>
                  save.mutate(null, { onSuccess: () => notify.saved(t("turnedOff")), onError: notify.error }),
                )
              }
            >
              {t("turnOff")}
            </Button>
          )}
          <Explained info={tips("antivirus")}>
            <Button size="xs" variant="default" onClick={() => setOpen(true)}>
              {t("choose")}
            </Button>
          </Explained>
        </>
      }
    >
      <p className="m-0 text-sm" role="status">
        {a.address ? t(a.chosen ? "usingChosen" : "usingEnv", { address: a.address }) : t("none")}
      </p>
      <FormModal opened={open} onClose={() => setOpen(false)} title={t("choose")} size="md">
        <AddressForm initial={a.chosen ? (a.address ?? "") : ""} onDone={() => setOpen(false)} />
      </FormModal>
    </Card>
  );
}

function AddressForm({ initial, onDone }: { initial: string; onDone: () => void }) {
  const t = useTranslations("server.antivirus");
  const tc = useTranslations();
  const notify = useNotify();
  const save = useSetAntivirus();
  const [address, setAddress] = useState(initial);
  const errs = fieldErrors(save.error, tc);
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate(address.trim(), {
          onSuccess: () => {
            notify.saved(t("saved"));
            onDone();
          },
        });
      }}
    >
      <TextInput
        label={t("address")}
        description={t("addressHelp")}
        placeholder="clamav:3310"
        value={address}
        onChange={(e) => setAddress(e.currentTarget.value)}
        error={errs.address}
        data-autofocus
        required
      />
      {save.isError && !errs.address && <Alert color="red">{errorMessage(save.error, tc)}</Alert>}
      <FormActions onCancel={onDone}>
        <SubmitButton loading={save.isPending} disabled={!address.trim()}>
          {t("testAndSave")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
