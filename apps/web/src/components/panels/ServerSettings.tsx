"use client";

import { Alert, Badge, Button, Switch, TextInput } from "@mantine/core";
import { IconAlertTriangle, IconDatabaseExport, IconDownload, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { DisabledReason, InfoBadge, SubmitButton } from "@/components/Explain";
import { FormActions, FormModal } from "@/components/FormModal";
import {
  usePlatform,
  useServer,
  useSetAntivirus,
  useSetBackups,
  useSetPlatformServices,
  type ServerAction,
  type ServerComponent,
  type ServerInfo,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { ServerJobModal } from "./server/ServerJob";
import { Card, PanelSkeleton, useNotify } from "./ui";

/** Memory each optional part may use, in GiB (its limit in compose.yml). */
const memoryOf: Record<ServerComponent, number> = { antivirus: 3, voice: 2, sandbox: 1, relaynest: 1 };

function Command({ children }: { children: string }) {
  return <code className="rounded-md bg-surface px-1.5 py-0.5 font-mono text-xs break-all">{children}</code>;
}

/** Administration → Server (ADR-0063): the optional parts, the backups and the antivirus. */
export function ServerSettings() {
  const tc = useTranslations();
  const server = useServer();
  const platform = usePlatform();
  const [action, setAction] = useState<ServerAction | null>(null);

  if (server.isPending) return <PanelSkeleton />;
  if (server.isError) return <Alert color="red">{errorMessage(server.error, tc)}</Alert>;
  const s = server.data;
  const busy = s.status?.job?.state === "running";

  return (
    <div className="flex flex-col gap-4">
      <Parts server={s} onAction={setAction} busy={busy} platform={platform.data} />
      <Backups server={s} onAction={setAction} busy={busy} />
      <Antivirus server={s} />
      <ServerJobModal action={action} onClose={() => setAction(null)}>
        {action && <Before action={action} server={s} />}
      </ServerJobModal>
    </div>
  );
}

/** What the window says before an action starts. */
function Before({ action, server }: { action: ServerAction; server: ServerInfo }) {
  const t = useTranslations("server");
  const format = useFormatter();
  const gib = (n: number) => format.number(n, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 });
  if (action.kind === "install") {
    const free = (server.status?.memory_available_bytes ?? 0) / 2 ** 30;
    const need = memoryOf[action.component];
    return (
      <div className="flex flex-col gap-2 text-sm">
        <p className="m-0">{t(`parts.${action.component}.what`)}</p>
        <p className="m-0">{t("parts.memory", { need: gib(need), free: gib(free) })}</p>
        {free < need && (
          <p className="m-0 flex items-start gap-2">
            <IconAlertTriangle size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden="true" />
            {t("parts.short")}
          </p>
        )}
      </div>
    );
  }
  if (action.kind === "uninstall")
    return <p className="m-0 text-sm">{t(`parts.${action.component}.removing`)}</p>;
  return <p className="m-0 text-sm">{t("backups.what")}</p>;
}

function Parts({
  server,
  onAction,
  busy,
  platform,
}: {
  server: ServerInfo;
  onAction: (a: ServerAction) => void;
  busy: boolean;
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
          {(["antivirus", "voice"] as const).map((part) => (
            <DisabledReason key={part} reason={blocked && t(`parts.blocked.${blocked}`)} className="flex">
              <Switch
                label={t(`parts.${part}.name`)}
                description={t(`parts.${part}.what`)}
                checked={platform.services[part]}
                disabled={Boolean(blocked) || setServices.isPending}
                onChange={(e) =>
                  setServices.mutate(
                    { ...platform.services, [part]: e.currentTarget.checked },
                    { onError: notify.error },
                  )
                }
              />
            </DisabledReason>
          ))}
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
        <ul className="m-0 flex list-none flex-col gap-2 p-0 text-sm">
          {(["antivirus", "voice", "sandbox", "relaynest"] as const).map((part) => (
            <li key={part} className="flex flex-col gap-1">
              <b>{t(`parts.${part}.name`)}</b>
              <span className="text-muted">{t(`parts.${part}.what`)}</span>
              <span>
                <Command>{`./install.sh component add ${part}`}</Command>
              </span>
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
      intro={t("parts.machine", {
        memory: gib(st.memory_bytes),
        free: gib(st.memory_available_bytes),
        disk: gib(st.disk_free_bytes),
      })}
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
              <div className="flex min-w-0 flex-col gap-1 sm:flex-[1_1_280px]">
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
                    {t("parts.needs", {
                      need: format.number(memoryOf[c.component], { style: "unit", unit: "gigabyte" }),
                    })}
                  </span>
                )}
              </div>
              <DisabledReason
                reason={busy ? t("manager.busy") : noGvisor ? t("parts.sandbox.noGvisor") : null}
              >
                {c.installed ? (
                  <Button
                    size="xs"
                    variant="default"
                    color="red"
                    leftSection={<IconTrash size={14} />}
                    disabled={busy}
                    onClick={() => onAction({ kind: "uninstall", component: c.component })}
                  >
                    {t("parts.remove")}
                  </Button>
                ) : (
                  <Button
                    size="xs"
                    leftSection={<IconDownload size={14} />}
                    disabled={busy || noGvisor}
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
  busy: boolean;
}) {
  const t = useTranslations("server.backups");
  const format = useFormatter();
  const notify = useNotify();
  const save = useSetBackups();
  const b = server.backups;
  const manager = Boolean(server.manager && server.status);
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
          <DisabledReason reason={busy ? t("busy") : null}>
            <Button
              size="xs"
              leftSection={<IconDatabaseExport size={14} />}
              disabled={busy}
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
          <p className="m-0 flex items-start gap-2">
            <IconAlertTriangle size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden="true" />
            {t("failed", {
              time: format.dateTime(new Date(b.failed_at), { dateStyle: "medium", timeStyle: "short" }),
            })}
          </p>
        )}
        {!manager && (
          <p className="m-0 text-muted">
            {t("byHand")} <Command>./install.sh backup</Command>
          </p>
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
    </Card>
  );
}

function Antivirus({ server }: { server: ServerInfo }) {
  const t = useTranslations("server.antivirus");
  const notify = useNotify();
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
                save.mutate(null, { onSuccess: () => notify.saved(t("turnedOff")), onError: notify.error })
              }
            >
              {t("turnOff")}
            </Button>
          )}
          <Button size="xs" variant="default" onClick={() => setOpen(true)}>
            {t("choose")}
          </Button>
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
