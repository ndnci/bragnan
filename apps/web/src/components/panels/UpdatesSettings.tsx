"use client";

import { Alert, Button, Loader, PasswordInput, Switch, TextInput } from "@mantine/core";
import {
  IconAlertTriangle,
  IconCircleCheck,
  IconExternalLink,
  IconRefresh,
  IconRocket,
} from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { Command } from "@/components/Copy";
import { DisabledReason, GuideLink, SubmitButton } from "@/components/Explain";
import { FormActions, FormModal } from "@/components/FormModal";
import {
  useCheckUpdates,
  useConnectPlatform,
  useDisconnectPlatform,
  usePlatform,
  useServer,
  useSetUpdateChecks,
  useTestPlatform,
  useUpdates,
  useUpdateThroughPlatform,
  type PlatformSettings,
  type Release,
  type ServerAction,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { ReleaseNotes } from "@/lib/releaseNotes";
import { ServerJobModal } from "./server/ServerJob";
import { OptionCard } from "./OptionsSettings";
import { Card, PanelSkeleton, useNotify } from "./ui";

/**
 * Administration → Updates (H-003, ADR-0063, ADR-0064): what is new in each version, and an Update
 * button that works the way this instance is installed: the manager, the self-hosting platform, or
 * the steps to follow by hand.
 */
export function UpdatesSettings() {
  const t = useTranslations("updates");
  const tc = useTranslations();
  const format = useFormatter();
  const notify = useNotify();
  const status = useUpdates();
  const checkNow = useCheckUpdates();
  const setChecks = useSetUpdateChecks();
  const platform = usePlatform();

  if (status.isPending) return <PanelSkeleton />;
  if (status.isError) return <Alert color="red">{errorMessage(status.error, tc)}</Alert>;
  const s = status.data;
  const latest = s.releases[0];
  const on = s.enabled && s.checks_on;
  const p = platform.data?.platform ? platform.data : null;

  return (
    <div className="flex flex-col gap-4">
      <Card
        id="updates-status"
        title={t("title")}
        intro={t("current", { version: s.current_version })}
        actions={
          s.enabled && (
            <DisabledReason reason={s.checks_on ? null : t("checkNowOff")}>
              <Button
                size="xs"
                variant="default"
                leftSection={<IconRefresh size={14} />}
                loading={checkNow.isPending}
                disabled={!s.checks_on}
                onClick={() => checkNow.mutate(undefined, { onError: notify.error })}
              >
                {t("checkNow")}
              </Button>
            </DisabledReason>
          )
        }
      >
        {!s.enabled ? (
          <div className="flex flex-col gap-2 text-sm">
            <p className="m-0">{t("off")}</p>
            <p className="m-0 text-muted">{t("offHow")}</p>
            <GuideLink page="docs/operations/updates#update-checks" />
          </div>
        ) : (
          <div className="flex flex-col gap-3 text-sm">
            <Switch
              label={t("checksLabel")}
              description={t("checksHelp")}
              checked={s.checks_on}
              disabled={setChecks.isPending}
              onChange={(e) => setChecks.mutate(e.currentTarget.checked, { onError: notify.error })}
            />
            {on && (
              <div className="flex flex-col gap-2" role="status">
                <p className="m-0">
                  {latest
                    ? s.releases.length > 1
                      ? t("availableMany", { version: latest.version, count: s.releases.length })
                      : t("available", { version: latest.version })
                    : s.checked_at
                      ? t("upToDate")
                      : t("never")}
                </p>
                <p className="m-0 text-xs text-muted">
                  {t("channel", { channel: s.channel ?? "stable" })}
                  {s.checked_at &&
                    ` · ${t("checkedAt", { time: format.dateTime(new Date(s.checked_at), { dateStyle: "medium", timeStyle: "short" }) })}`}
                </p>
                {s.error && (
                  <p className="m-0 flex items-start gap-2 text-sm">
                    <IconAlertTriangle size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden="true" />
                    {t(`errors.${s.error}`)}
                  </p>
                )}
              </div>
            )}
          </div>
        )}
      </Card>
      {s.enabled && <OptionCard id="updates" />}
      {p && <PlatformCard platform={p} />}
      {latest && <UpdateCard release={latest} current={s.current_version} manager={s.manager} platform={p} />}
      {s.releases.map((r) => (
        <ReleaseCard key={r.version} release={r} />
      ))}
    </div>
  );
}

function ReleaseCard({ release }: { release: Release }) {
  const t = useTranslations("updates");
  const locale = useLocale();
  const format = useFormatter();
  const notes = release.notes[locale] ?? release.notes.en ?? Object.values(release.notes)[0];
  return (
    <Card
      id={`release-${release.version}`}
      title={t("whatsNew", { version: release.version })}
      intro={format.dateTime(new Date(`${release.date}T12:00:00Z`), { dateStyle: "long" })}
      actions={
        release.url && (
          <Button
            component="a"
            href={release.url}
            target="_blank"
            rel="noopener noreferrer"
            size="compact-xs"
            variant="default"
            rightSection={<IconExternalLink size={12} />}
          >
            {t("fullNotes")}
          </Button>
        )
      }
    >
      {release.breaking && (
        <p className="m-0 flex items-start gap-2 rounded-xl border border-line bg-surface p-3 text-sm">
          <IconAlertTriangle size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden="true" />
          {t("breaking")}
        </p>
      )}
      {notes ? <ReleaseNotes notes={notes} /> : <p className="m-0 text-sm text-muted">{t("noNotes")}</p>}
    </Card>
  );
}

/** How this instance moves to the newest version. */
function UpdateCard({
  release,
  current,
  manager,
  platform,
}: {
  release: Release;
  current: string;
  manager: boolean;
  platform: PlatformSettings | null;
}) {
  const t = useTranslations("updates");
  const rollback =
    release.rollback === "safe"
      ? t("rollbackSafe", { version: current })
      : t("rollbackRestore", { version: current });
  if (manager) return <ManagerUpdate release={release} rollback={rollback} />;
  if (platform) return <PlatformUpdate release={release} platform={platform} rollback={rollback} />;
  return <HowTo release={release} rollback={rollback} />;
}

function ManagerUpdate({ release, rollback }: { release: Release; rollback: string }) {
  const t = useTranslations("updates");
  const server = useServer();
  const [action, setAction] = useState<ServerAction | null>(null);
  const busy = server.data?.status?.job?.state === "running";
  const silent = server.data && !server.data.status;
  const reason = !release.bundle
    ? t("noBundle")
    : silent
      ? t("managerSilent")
      : busy
        ? t("managerBusy")
        : null;
  return (
    <Card
      id="updates-how"
      title={t("updateTitle", { version: release.version })}
      intro={t("managerIntro")}
      actions={
        <DisabledReason reason={reason}>
          <Button
            size="xs"
            leftSection={<IconRocket size={14} />}
            disabled={Boolean(reason)}
            onClick={() => setAction({ kind: "update", version: release.version })}
          >
            {t("updateNow")}
          </Button>
        </DisabledReason>
      }
    >
      <p className="m-0 text-sm">{rollback}</p>
      <ServerJobModal action={action} onClose={() => setAction(null)}>
        <div className="flex flex-col gap-2 text-sm">
          <p className="m-0">{t("managerSteps", { version: release.version })}</p>
          {release.breaking && <p className="m-0 font-medium">{t("breaking")}</p>}
          <p className="m-0">{rollback}</p>
        </div>
      </ServerJobModal>
    </Card>
  );
}

function HowTo({ release, rollback }: { release: Release; rollback: string }) {
  const t = useTranslations("updates");
  return (
    <Card id="updates-how" title={t("howTitle")} intro={t("howIntro")}>
      <div className="flex flex-col gap-1.5 text-sm">
        {t("stepInstaller")}
        <Command>{`./install.sh update --version ${release.version}`}</Command>
      </div>
      <p className="m-0 text-sm">{t("otherwise")}</p>
      <ol className="m-0 flex list-decimal flex-col gap-2 ps-5 text-sm">
        <li>{t("stepBackup")}</li>
        <li>
          <div className="flex flex-col gap-1.5">
            {t("stepVersion", { version: release.version })}
            <Command>{`BRAGNAN_VERSION=${release.version}`}</Command>
          </div>
        </li>
        <li>
          <div className="flex flex-col gap-1.5">
            {t("stepPull")}
            <Command>docker compose pull && docker compose up -d</Command>
          </div>
        </li>
        <li>{t("stepCheck")}</li>
      </ol>
      <p className="m-0 text-sm">{rollback}</p>
    </Card>
  );
}

function PlatformUpdate({
  release,
  platform,
  rollback,
}: {
  release: Release;
  platform: PlatformSettings;
  rollback: string;
}) {
  const t = useTranslations("updates.platform");
  const tu = useTranslations("updates");
  const tc = useTranslations();
  const update = useUpdateThroughPlatform();
  const [open, setOpen] = useState(false);
  const change = platform.change;
  const running = change?.state === "running";
  const reason = platform.update_blocked
    ? tc(`errors.fields.platform_${platform.update_blocked}`)
    : !platform.connection
      ? t("connectFirst")
      : running
        ? tc("errors.fields.platform_change_running")
        : null;
  const name = t(`names.${platform.platform}`);
  return (
    <Card
      id="updates-how"
      title={tu("updateTitle", { version: release.version })}
      intro={t("intro", { platform: name })}
      actions={
        <DisabledReason reason={reason}>
          <Button
            size="xs"
            leftSection={<IconRocket size={14} />}
            disabled={Boolean(reason)}
            onClick={() => setOpen(true)}
          >
            {tu("updateNow")}
          </Button>
        </DisabledReason>
      }
    >
      {change?.kind === "update" && (
        <p className="m-0 flex items-start gap-2 text-sm" role="status">
          {running ? (
            <Loader size={14} />
          ) : change.state === "succeeded" ? (
            <IconCircleCheck size={16} className="mt-0.5 shrink-0 text-ok" aria-hidden="true" />
          ) : (
            <IconAlertTriangle size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden="true" />
          )}
          {running
            ? t("running", { version: change.target })
            : change.state === "succeeded"
              ? t("succeeded", { version: change.target })
              : change.error
                ? tc(`errors.fields.platform_${change.error}`)
                : t("failed")}
        </p>
      )}
      <p className="m-0 text-sm">{rollback}</p>
      <FormModal
        opened={open}
        onClose={() => setOpen(false)}
        title={tu("updateTitle", { version: release.version })}
        size="md"
      >
        <div className="flex flex-col gap-4 text-sm">
          <p className="m-0">{t("confirm", { platform: name, version: release.version })}</p>
          <p className="m-0">{t("backupFirst")}</p>
          {update.isError && <Alert color="red">{errorMessage(update.error, tc)}</Alert>}
          <FormActions onCancel={() => setOpen(false)}>
            <Button
              loading={update.isPending}
              onClick={() => update.mutate(release.version, { onSuccess: () => setOpen(false) })}
            >
              {tu("updateNow")}
            </Button>
          </FormActions>
        </div>
      </FormModal>
    </Card>
  );
}

/** Bragnan runs on Coolify, Dokploy or OpenShip: the connection that lets it update through it. */
function PlatformCard({ platform }: { platform: PlatformSettings }) {
  const t = useTranslations("updates.platform");
  const tc = useTranslations();
  const notify = useNotify();
  const test = useTestPlatform();
  const disconnect = useDisconnectPlatform();
  const [open, setOpen] = useState(false);
  const c = platform.connection;
  const name = t(`names.${platform.platform}`);
  return (
    <Card
      id="updates-platform"
      title={t("title", { platform: name })}
      intro={
        c
          ? t("connected", { name: c.resource_name, address: c.address })
          : t("notConnected", { platform: name })
      }
      actions={
        <>
          {c && (
            <Button
              size="xs"
              variant="default"
              loading={test.isPending}
              onClick={() =>
                test.mutate(undefined, {
                  onSuccess: (now) =>
                    now.connection?.last_test_error
                      ? notify.warn(t("testFailed"))
                      : notify.saved(t("testOk")),
                  onError: notify.error,
                })
              }
            >
              {t("test")}
            </Button>
          )}
          {c && (
            <Button
              size="xs"
              variant="default"
              color="red"
              loading={disconnect.isPending}
              onClick={() => disconnect.mutate(undefined, { onError: notify.error })}
            >
              {t("disconnect")}
            </Button>
          )}
          <Button size="xs" variant={c ? "default" : "filled"} onClick={() => setOpen(true)}>
            {c ? t("change") : t("connect")}
          </Button>
        </>
      }
    >
      {c?.last_test_error && (
        <p className="m-0 flex items-start gap-2 text-sm">
          <IconAlertTriangle size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden="true" />
          {tc(`errors.fields.platform_${c.last_test_error}`)}
        </p>
      )}
      <FormModal opened={open} onClose={() => setOpen(false)} title={t("connectTitle", { platform: name })}>
        <ConnectForm platform={platform} onDone={() => setOpen(false)} />
      </FormModal>
    </Card>
  );
}

function ConnectForm({ platform, onDone }: { platform: PlatformSettings; onDone: () => void }) {
  const t = useTranslations("updates.platform");
  const tc = useTranslations();
  const notify = useNotify();
  const connect = useConnectPlatform();
  const c = platform.connection;
  const [address, setAddress] = useState(c?.address ?? "");
  const [token, setToken] = useState("");
  const [resource, setResource] = useState(c?.resource_id ?? platform.known_resource_id ?? "");
  const [password, setPassword] = useState("");
  const errs = fieldErrors(connect.error, tc);
  const keepsToken = Boolean(c && address.trim() === c.address);
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        connect.mutate(
          { address: address.trim(), token: token || null, resource_id: resource.trim() || null, password },
          {
            onSuccess: () => {
              notify.saved(t("saved"));
              onDone();
            },
          },
        );
      }}
    >
      <p className="m-0 text-sm text-muted">{t(`how.${platform.platform}`)}</p>
      <TextInput
        label={t("address")}
        description={t("addressHelp")}
        placeholder="https://"
        value={address}
        onChange={(e) => setAddress(e.currentTarget.value)}
        error={errs.address}
        data-autofocus
        required
      />
      <PasswordInput
        label={t("token")}
        description={keepsToken ? t("tokenKept", { hint: c?.token_hint ?? "" }) : t("tokenHelp")}
        autoComplete="off"
        value={token}
        onChange={(e) => setToken(e.currentTarget.value)}
        error={errs.token}
        required={!keepsToken}
      />
      {!platform.known_resource_id && (
        <TextInput
          label={t("resource")}
          description={t("resourceHelp")}
          value={resource}
          onChange={(e) => setResource(e.currentTarget.value)}
          error={errs.resource_id}
        />
      )}
      <PasswordInput
        label={t("password")}
        description={t("passwordHelp")}
        autoComplete="current-password"
        value={password}
        onChange={(e) => setPassword(e.currentTarget.value)}
        error={errs.password}
        required
      />
      {connect.isError && Object.keys(errs).length === 0 && (
        <Alert color="red">{errorMessage(connect.error, tc)}</Alert>
      )}
      <FormActions onCancel={onDone}>
        <SubmitButton
          loading={connect.isPending}
          disabled={!address.trim() || !password || (!keepsToken && !token)}
        >
          {t("testAndSave")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
