"use client";

import { Alert, Button, Loader, PasswordInput, Switch, TextInput } from "@mantine/core";
import {
  IconAlertTriangle,
  IconCircleCheck,
  IconClockCheck,
  IconExternalLink,
  IconInfoCircle,
  IconListDetails,
  IconRefresh,
  IconRocket,
} from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Command } from "@/components/Copy";
import { DisabledReason, GuideLink, InfoBadge, SubmitButton } from "@/components/Explain";
import { FormActions, FormModal } from "@/components/FormModal";
import {
  useCheckUpdates,
  useConnectPlatform,
  useDisconnectPlatform,
  useInstanceSettings,
  usePlatform,
  useServer,
  useSetUpdateChecks,
  useTestPlatform,
  useUpdates,
  useUpdateThroughPlatform,
  type PlatformSettings,
  type Release,
  type ServerAction,
  type Updates,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { ReleaseNotes } from "@/lib/releaseNotes";
import { RunningJob, useServerBusy } from "./server/RunningJob";
import { ServerJobModal } from "./server/ServerJob";
import { InstallCountCard } from "./InstallCount";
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
  // Only the check asked for with the button says how it went.
  const asked = useRef(false);
  const seen = status.data;
  useEffect(() => {
    if (!seen || seen.checking || !asked.current) return;
    asked.current = false;
    if (seen.error) notify.warn(t(`errorTitles.${seen.error}`));
    else notify.saved(seen.releases.length > 0 ? t("found", { count: seen.releases.length }) : t("upToDate"));
  }, [seen, notify, t]);

  if (status.isPending) return <PanelSkeleton />;
  if (status.isError) return <Alert color="red">{errorMessage(status.error, tc)}</Alert>;
  const s = status.data;
  const latest = s.releases[0];
  const on = s.enabled && s.checks_on;
  const p = platform.data?.platform ? platform.data : null;

  return (
    <div className="flex flex-col gap-4">
      {s.manager && <RunningJob only="update" />}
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
                loading={checkNow.isPending || s.checking}
                disabled={!s.checks_on}
                onClick={() =>
                  checkNow.mutate(undefined, {
                    onSuccess: () => {
                      asked.current = true;
                    },
                    onError: notify.error,
                  })
                }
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
                {/* A check that failed says nothing of being up to date: the reason is below. */}
                {(s.checking || latest || !s.error) && (
                  <p className="m-0">
                    {s.checking
                      ? t("checking")
                      : latest
                        ? s.releases.length > 1
                          ? t("availableMany", { version: latest.version, count: s.releases.length })
                          : t("available", { version: latest.version })
                        : s.checked_at
                          ? t("upToDate")
                          : t("never")}
                  </p>
                )}
                <p className="m-0 text-xs text-muted">
                  {t("channel", { channel: s.channel ?? "stable" })}
                  {s.checked_at &&
                    ` · ${t("checkedAt", { time: format.dateTime(new Date(s.checked_at), { dateStyle: "medium", timeStyle: "short" }) })}`}
                </p>
                {s.error && !s.checking && (
                  <Alert
                    color={s.error === "not_published" ? "blue" : "yellow"}
                    title={t(`errorTitles.${s.error}`)}
                    icon={
                      s.error === "not_published" ? (
                        <IconInfoCircle size={18} aria-hidden="true" />
                      ) : (
                        <IconAlertTriangle size={18} aria-hidden="true" />
                      )
                    }
                  >
                    {t(`errors.${s.error}`)}
                  </Alert>
                )}
              </div>
            )}
          </div>
        )}
      </Card>
      {s.enabled && <OptionCard id="updates" />}
      {on && <ByItself auto={s.auto} onPlatform={p !== null} />}
      {p && <PlatformCard platform={p} />}
      {s.releases.map((r) => (
        <VersionCard
          key={r.version}
          release={r}
          newest={r === latest}
          current={s.current_version}
          manager={s.manager}
          platform={p}
        />
      ))}
      {latest && !s.manager && !p && <HowTo release={latest} current={s.current_version} />}
      <InstallCountCard />
    </div>
  );
}

/** What installs itself, and when; or why nothing does (ADR-0121). */
function ByItself({ auto, onPlatform }: { auto: Updates["auto"]; onPlatform: boolean }) {
  const t = useTranslations("updates.auto");
  const format = useFormatter();
  const mode = useInstanceSettings()
    .data?.groups.flatMap((g) => g.settings)
    .find((s) => s.id === "auto_updates")
    ?.fields.find((f) => f.name === "value")?.value;
  if (!mode) return null;
  const at = auto.at && new Date(auto.at);
  const said =
    mode === "none"
      ? null
      : !auto.by
        ? t(onPlatform ? "connectFirst" : "needsManager")
        : auto.version && at
          ? t("next", {
              version: auto.version,
              time: format.dateTime(at, { dateStyle: "full", timeStyle: "short", timeZone: auto.time_zone }),
              zone: auto.time_zone,
            })
          : t("nothing", { zone: auto.time_zone });
  if (!said && !auto.failed) return null;
  return (
    <div className="flex flex-col gap-2 px-1 text-sm text-muted" role="status" data-testid="auto-updates">
      {said && (
        <p className="m-0 flex items-start gap-2">
          <IconClockCheck size={16} className="mt-0.5 shrink-0" aria-hidden="true" />
          {said}
        </p>
      )}
      {auto.failed && (
        <p className="m-0 flex items-start gap-2">
          <IconAlertTriangle size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden="true" />
          {t("failed", { version: auto.failed })}
        </p>
      )}
    </div>
  );
}

/** One version after this one: what it changes, and how to install it when that can be done from here. */
function VersionCard({
  release,
  newest,
  current,
  manager,
  platform,
}: {
  release: Release;
  newest: boolean;
  current: string;
  manager: boolean;
  platform: PlatformSettings | null;
}) {
  const t = useTranslations("updates");
  const format = useFormatter();
  const props: VersionProps = {
    release,
    heading: {
      id: `release-${release.version}`,
      title: t("updateTitle", { version: release.version }),
      intro: format.dateTime(new Date(`${release.date}T12:00:00Z`), { dateStyle: "long" }),
      badge: newest && (
        <InfoBadge info={t("latestInfo")} size="sm" variant="light">
          {t("latest")}
        </InfoBadge>
      ),
    },
    changelog: <Changelog release={release} />,
    about: (
      <div className="flex flex-col gap-2 text-sm">
        {release.breaking && (
          <p className="m-0 flex items-start gap-2 rounded-xl border border-line bg-surface p-3">
            <IconAlertTriangle size={16} className="mt-0.5 shrink-0 text-warn" aria-hidden="true" />
            {t("breaking")}
          </p>
        )}
        <p className="m-0">{rollbackText(t, release, current)}</p>
      </div>
    ),
  };
  if (manager) return <ManagerUpdate {...props} />;
  if (platform) return <PlatformUpdate {...props} platform={platform} />;
  return (
    <Card {...props.heading} actions={props.changelog}>
      {props.about}
    </Card>
  );
}

interface VersionProps {
  release: Release;
  heading: { id: string; title: string; intro: string; badge: ReactNode };
  changelog: ReactNode;
  /** What to know before installing it. */
  about: ReactNode;
}

function rollbackText(t: ReturnType<typeof useTranslations<"updates">>, release: Release, current: string) {
  return release.rollback === "safe"
    ? t("rollbackSafe", { version: current })
    : t("rollbackRestore", { version: current });
}

/** What a version changes, in a window of its own: the list stays short however many there are. */
function Changelog({ release }: { release: Release }) {
  const t = useTranslations("updates");
  const locale = useLocale();
  const [open, setOpen] = useState(false);
  const notes = release.notes[locale] ?? release.notes.en ?? Object.values(release.notes)[0];
  return (
    <>
      <Button
        size="xs"
        variant="default"
        leftSection={<IconListDetails size={14} />}
        aria-label={t("changelogOf", { version: release.version })}
        onClick={() => setOpen(true)}
      >
        {t("changelog")}
      </Button>
      <FormModal
        opened={open}
        onClose={() => setOpen(false)}
        title={t("whatsNew", { version: release.version })}
        size="lg"
      >
        <div className="flex flex-col gap-4">
          {notes ? <ReleaseNotes notes={notes} /> : <p className="m-0 text-sm text-muted">{t("noNotes")}</p>}
          {release.url && (
            <Button
              component="a"
              href={release.url}
              target="_blank"
              rel="noopener noreferrer"
              size="xs"
              variant="default"
              className="self-start"
              rightSection={<IconExternalLink size={14} />}
            >
              {t("fullNotes")}
            </Button>
          )}
        </div>
      </FormModal>
    </>
  );
}

function ManagerUpdate({ release, heading, changelog, about }: VersionProps) {
  const t = useTranslations("updates");
  const server = useServer();
  const [action, setAction] = useState<ServerAction | null>(null);
  const busy = useServerBusy();
  const silent = server.data && !server.data.status;
  const reason = !release.bundle ? t("noBundle") : silent ? t("managerSilent") : busy;
  return (
    <Card
      {...heading}
      actions={
        <>
          {changelog}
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
        </>
      }
    >
      <p className="m-0 text-sm">{t("managerIntro")}</p>
      {about}
      <ServerJobModal action={action} onClose={() => setAction(null)}>
        <div className="flex flex-col gap-2 text-sm">
          <p className="m-0">{t("managerSteps", { version: release.version })}</p>
          {about}
        </div>
      </ServerJobModal>
    </Card>
  );
}

function HowTo({ release, current }: { release: Release; current: string }) {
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
      <p className="m-0 text-sm">{rollbackText(t, release, current)}</p>
    </Card>
  );
}

function PlatformUpdate({
  release,
  heading,
  changelog,
  about,
  platform,
}: VersionProps & { platform: PlatformSettings }) {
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
      {...heading}
      actions={
        <>
          {changelog}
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
        </>
      }
    >
      <p className="m-0 text-sm">{t("intro", { platform: name })}</p>
      {change?.kind === "update" && change.target === release.version && (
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
      {about}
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
