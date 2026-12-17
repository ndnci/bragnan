"use client";

import { Alert, Anchor, Button, Checkbox, Modal, PasswordInput, Switch } from "@mantine/core";
import { IconArrowLeft, IconDownload, IconExternalLink } from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import {
  appFileUrl,
  useClearAppSecret,
  useInstallApp,
  useRollbackApp,
  useSetAppSecret,
  useSwitchAppVersion,
  useUninstallApp,
  useUpdateAppFlags,
  type App,
  type AppInstall,
  type AppVersion,
} from "@/lib/api";
import { DisabledReason, InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { AppIcon } from "../AppsPanel";
import { Card, useNotify } from "../ui";
import { AppFrame } from "./AppFrame";
import { AppVersions } from "./AppAdmin";
import { PermissionReview } from "./PermissionReview";
import { appName, describePermission, localized } from "./text";

type Review = { kind: "install" | "update" | "rollback"; version: AppVersion; permissions: string[] };

export function AppDetails({ app, admin, onBack }: { app: App; admin: boolean; onBack: () => void }) {
  const t = useTranslations("apps");
  const locale = useLocale();
  const notify = useNotify();
  const install = useInstallApp();
  const switchVersion = useSwitchAppVersion();
  const rollback = useRollbackApp();
  const [review, setReview] = useState<Review | null>(null);
  const [open, setOpen] = useState(false);
  const inst = app.installed;
  const version = (inst && app.versions.find((v) => v.checksum === inst.checksum)) || app.latest;
  const name = appName(app, locale);
  const blocked = inst?.blocked ?? (inst ? null : app.latest.blocked);

  const confirm = () => {
    if (!review) return;
    const done = { onSuccess: () => setReview(null), onError: notify.error };
    if (review.kind === "install")
      install.mutate({ checksum: review.version.checksum, accepted_permissions: review.permissions }, done);
    else if (review.kind === "update")
      switchVersion.mutate(
        { app_id: app.app_id, checksum: review.version.checksum, accepted_permissions: review.permissions },
        done,
      );
    else rollback.mutate({ app_id: app.app_id, accepted_permissions: review.permissions }, done);
  };

  const runnable = inst && inst.enabled && !inst.blocked;
  if (open && runnable && version.ui_entry)
    return (
      <div className="flex flex-col gap-3">
        <div className="flex items-center gap-3">
          <Button
            variant="subtle"
            size="compact-sm"
            leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
            onClick={() => setOpen(false)}
          >
            {t("details.backToApp", { name })}
          </Button>
        </div>
        <AppFrame appId={app.app_id} checksum={version.checksum} entry={version.ui_entry} title={name} />
      </div>
    );

  return (
    <div className="flex flex-col gap-4">
      <div>
        <Button
          variant="subtle"
          size="compact-sm"
          leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
          onClick={onBack}
        >
          {t("details.back")}
        </Button>
      </div>

      <Card
        id="app-about"
        title={name}
        intro={localized(app.description, locale)}
        actions={
          inst ? (
            runnable &&
            version.ui_entry && (
              <Button size="compact-sm" onClick={() => setOpen(true)}>
                {t("details.open")}
              </Button>
            )
          ) : (
            <DisabledReason reason={app.latest.blocked ? t("badgesInfo.blocked") : null}>
              <Button
                size="compact-sm"
                disabled={!!app.latest.blocked}
                onClick={() =>
                  setReview({ kind: "install", version: app.latest, permissions: app.latest.permissions })
                }
              >
                {t("details.install")}
              </Button>
            </DisabledReason>
          )
        }
      >
        <div className="flex flex-wrap items-center gap-3">
          <AppIcon app={app} size={48} />
          <dl className="m-0 grid flex-1 grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-xs">
            <dt className="text-muted">{t("details.author")}</dt>
            <dd className="m-0">
              {app.author_url ? (
                <Anchor href={app.author_url} target="_blank" rel="noopener noreferrer" size="xs">
                  {app.author}
                </Anchor>
              ) : (
                app.author
              )}
            </dd>
            <dt className="text-muted">{t("details.version")}</dt>
            <dd className="m-0 flex flex-wrap items-center gap-1">
              {version.version}
              {version.source === "draft" ? (
                <InfoBadge info={t("badgesInfo.draft")} size="xs" variant="light" color="grape">
                  {t("badges.draft")}
                </InfoBadge>
              ) : version.trusted ? (
                <InfoBadge info={t("badgesInfo.verified")} size="xs" variant="light" color="accent">
                  {t("badges.verified")}
                </InfoBadge>
              ) : (
                <InfoBadge
                  info={version.signed ? t("badgesInfo.unknownPublisher") : t("badgesInfo.unsigned")}
                  size="xs"
                  variant="light"
                  color="yellow"
                >
                  {version.signed ? t("badges.unknownPublisher") : t("badges.unsigned")}
                </InfoBadge>
              )}
            </dd>
            <dt className="text-muted">{t("details.license")}</dt>
            <dd className="m-0">{app.license}</dd>
            {app.homepage && (
              <>
                <dt className="text-muted">{t("details.homepage")}</dt>
                <dd className="m-0">
                  <Anchor href={app.homepage} target="_blank" rel="noopener noreferrer" size="xs">
                    {new URL(app.homepage).host}
                    <IconExternalLink size={12} className="ml-1 inline" aria-hidden="true" />
                  </Anchor>
                </dd>
              </>
            )}
          </dl>
        </div>
        {blocked && (
          <Alert color="red" variant="light" title={t("details.blockedTitle")}>
            {blocked}
          </Alert>
        )}
        {version.screenshots.length > 0 && (
          <div className="flex gap-2 overflow-x-auto">
            {version.screenshots.map((s) => (
              // eslint-disable-next-line @next/next/no-img-element
              <img
                key={s}
                src={appFileUrl(version.checksum, s)}
                alt={t("details.screenshot", { name })}
                className="h-40 rounded-lg border border-line"
              />
            ))}
          </div>
        )}
      </Card>

      {inst?.update && (
        <Alert color="accent" variant="light" title={t("update.title", { version: inst.update.version })}>
          <div className="flex flex-col gap-2">
            <span className="text-sm">
              {inst.update.new_permissions.length > 0
                ? t("update.morePermissions")
                : t("update.samePermissions")}
            </span>
            <div>
              <Button
                size="compact-sm"
                onClick={() => {
                  const target = app.versions.find((v) => v.checksum === inst.update?.checksum);
                  if (target)
                    setReview({
                      kind: "update",
                      version: target,
                      permissions: inst.update?.new_permissions ?? [],
                    });
                }}
              >
                {t("update.apply")}
              </Button>
            </div>
          </div>
        </Alert>
      )}

      <Card id="app-can" title={t("details.canTitle")} intro={t("details.canIntro")}>
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {version.permissions.length === 0 && <li className="text-sm text-muted">{t("review.nothing")}</li>}
          {version.permissions.map((p) => (
            <li key={p} className="text-sm">
              {describePermission(
                p,
                t,
                locale,
                version,
                Object.fromEntries((inst?.secrets ?? []).map((s) => [s.name, localized(s.label, locale)])),
              )}
            </li>
          ))}
        </ul>
        {version.tools.length > 0 && (
          <div className="flex flex-col gap-2">
            <h4 className="m-0 text-xs font-semibold text-muted">{t("details.tools")}</h4>
            <ul className="m-0 flex list-none flex-wrap gap-2 p-0">
              {version.tools.map((tool) => (
                <li key={tool.name}>
                  <InfoBadge
                    info={t(`effectsInfo.${tool.effect}`)}
                    variant="light"
                    color={tool.risk === "low" ? "gray" : tool.risk === "sensitive" ? "yellow" : "red"}
                  >
                    {localized(tool.title, locale)} · {t(`effects.${tool.effect}`)}
                  </InfoBadge>
                </li>
              ))}
            </ul>
          </div>
        )}
      </Card>

      {inst && <Installed app={app} inst={inst} onRollback={(r) => setReview(r)} />}
      {admin && <AppVersions app={app} />}

      {review && (
        <PermissionReview
          opened
          title={t(`review.${review.kind}Title`, { name, version: review.version.version })}
          version={review.version}
          permissions={review.permissions}
          confirmLabel={t(`review.${review.kind}`)}
          busy={install.isPending || switchVersion.isPending || rollback.isPending}
          onConfirm={confirm}
          onClose={() => setReview(null)}
        />
      )}
    </div>
  );
}

function Installed({
  app,
  inst,
  onRollback,
}: {
  app: App;
  inst: AppInstall;
  onRollback: (r: Review) => void;
}) {
  const t = useTranslations("apps");
  const tc = useTranslations("common");
  const format = useFormatter();
  const locale = useLocale();
  const notify = useNotify();
  const flags = useUpdateAppFlags();
  const uninstall = useUninstallApp();
  const [removing, setRemoving] = useState(false);
  const [erase, setErase] = useState(false);
  const name = appName(app, locale);
  const previous = inst.rollback && app.versions.find((v) => v.checksum === inst.rollback?.checksum);

  return (
    <>
      <Card id="app-settings" title={t("installed.settings")}>
        <Switch
          color="accent"
          checked={inst.enabled}
          label={t("installed.enabled")}
          description={t("installed.enabledHint")}
          onChange={(e) =>
            flags.mutate({ app_id: app.app_id, enabled: e.currentTarget.checked }, { onError: notify.error })
          }
        />
        <Switch
          color="accent"
          checked={inst.pinned}
          label={t("installed.pinned")}
          description={t("installed.pinnedHint")}
          onChange={(e) =>
            flags.mutate({ app_id: app.app_id, pinned: e.currentTarget.checked }, { onError: notify.error })
          }
        />
        {inst.secrets.map((s) => (
          <SecretField key={s.name} appId={app.app_id} secret={s} />
        ))}
        <div className="flex flex-wrap items-center gap-2">
          {inst.data_bytes != null && (
            <Button
              component="a"
              href={`/api/v1/apps/${encodeURIComponent(app.app_id)}/data`}
              download
              variant="default"
              size="compact-sm"
              leftSection={<IconDownload size={14} aria-hidden="true" />}
            >
              {t("installed.export", {
                size: format.number(inst.data_bytes / 1024, { maximumFractionDigits: 0 }),
              })}
            </Button>
          )}
          {previous && (
            <Button
              variant="default"
              size="compact-sm"
              onClick={() =>
                onRollback({
                  kind: "rollback",
                  version: previous,
                  permissions: inst.rollback?.new_permissions ?? [],
                })
              }
            >
              {t("installed.rollback", { version: previous.version })}
            </Button>
          )}
          <Button variant="light" color="red" size="compact-sm" onClick={() => setRemoving(true)}>
            {t("installed.uninstall")}
          </Button>
        </div>
      </Card>
      <Modal
        opened={removing}
        onClose={() => setRemoving(false)}
        title={t("installed.uninstallTitle", { name })}
        centered
        closeButtonProps={{ "aria-label": tc("close") }}
      >
        <div className="flex flex-col gap-4">
          <p className="m-0 text-sm">{t("installed.uninstallBody")}</p>
          {inst.data_bytes != null && (
            <Checkbox
              checked={erase}
              onChange={(e) => setErase(e.currentTarget.checked)}
              label={t("installed.eraseData")}
              description={t("installed.eraseDataHint")}
            />
          )}
          <div className="flex justify-end gap-2">
            <Button variant="default" onClick={() => setRemoving(false)}>
              {tc("cancel")}
            </Button>
            <Button
              color="red"
              loading={uninstall.isPending}
              onClick={() =>
                uninstall.mutate(
                  { app_id: app.app_id, erase_data: erase },
                  { onSuccess: () => setRemoving(false), onError: notify.error },
                )
              }
            >
              {t("installed.uninstall")}
            </Button>
          </div>
        </div>
      </Modal>
    </>
  );
}

/** One secret of an app: whether it has a value (never shown), a form to set it, and its removal. */
function SecretField({ appId, secret }: { appId: string; secret: AppInstall["secrets"][number] }) {
  const t = useTranslations("apps.secrets");
  const locale = useLocale();
  const notify = useNotify();
  const clear = useClearAppSecret();
  const [editing, setEditing] = useState(false);
  const label = localized(secret.label, locale);
  const action = secret.set ? t("replace") : t("enter");
  return (
    <div className="flex flex-wrap items-center gap-2">
      <div className="min-w-0 flex-1">
        <span className="block text-sm font-medium">{label}</span>
        <span className="block text-xs text-muted">{secret.set ? t("isSet") : t("notSet")}</span>
      </div>
      <Button
        size="compact-sm"
        variant={secret.set ? "default" : "filled"}
        aria-label={`${action} · ${label}`}
        onClick={() => setEditing(true)}
      >
        {action}
      </Button>
      {secret.set && (
        <Button
          variant="default"
          size="compact-sm"
          aria-label={`${t("clear")} · ${label}`}
          loading={clear.isPending}
          onClick={() => clear.mutate({ app_id: appId, name: secret.name }, { onError: notify.error })}
        >
          {t("clear")}
        </Button>
      )}
      <FormModal opened={editing} onClose={() => setEditing(false)} title={label} size="md">
        <SecretForm appId={appId} name={secret.name} label={label} onDone={() => setEditing(false)} />
      </FormModal>
    </div>
  );
}

function SecretForm({
  appId,
  name,
  label,
  onDone,
}: {
  appId: string;
  name: string;
  label: string;
  onDone: () => void;
}) {
  const t = useTranslations("apps.secrets");
  const tc = useTranslations("common");
  const notify = useNotify();
  const save = useSetAppSecret();
  const [value, setValue] = useState("");
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={label}
      onSubmit={(e) => {
        e.preventDefault();
        if (!value) return;
        save.mutate(
          { app_id: appId, name, value },
          {
            onSuccess: () => {
              notify.saved(t("saved", { label }));
              onDone();
            },
            onError: notify.error,
          },
        );
      }}
    >
      <PasswordInput
        data-autofocus
        label={label}
        value={value}
        autoComplete="off"
        onChange={(e) => setValue(e.currentTarget.value)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!value} loading={save.isPending}>
          {tc("save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
