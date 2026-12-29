"use client";

import { Button, Checkbox, Modal, PasswordInput, Switch } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconDownload } from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useClearAppSecret,
  useRollbackApp,
  useSetAppSecret,
  useUninstallApp,
  useUpdateAppFlags,
  type App,
  type AppInstall,
  type AppVersion,
} from "@/lib/api";
import { useSure } from "@/lib/useSure";
import { InfoBadge, SubmitButton, Explained } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, useNotify } from "../ui";
import { PermissionReview } from "./PermissionReview";
import { appName, localized } from "./text";

type Review = { kind: "rollback"; version: AppVersion; permissions: string[] };

/** The settings of an installed app: on or off, its version, its secrets, its data, uninstalling. */
export function AppSettings({ app }: { app: App }) {
  const t = useTranslations("apps");
  const locale = useLocale();
  const notify = useNotify();
  const rollback = useRollbackApp();
  const [review, setReview] = useState<Review | null>(null);
  const inst = app.installed;
  if (!inst) return null;
  const name = appName(app, locale);
  return (
    <>
      {inst.blocked && (
        <Alert color="red" variant="light" title={t("details.blockedTitle")}>
          {inst.blocked}
        </Alert>
      )}
      <Installed app={app} inst={inst} onRollback={setReview} />
      {review && (
        <PermissionReview
          opened
          title={t("review.rollbackTitle", { name, version: review.version.version })}
          version={review.version}
          permissions={review.permissions}
          confirmLabel={t("review.rollback")}
          busy={rollback.isPending}
          onConfirm={() =>
            rollback.mutate(
              { app_id: app.app_id, accepted_permissions: review.permissions },
              { onSuccess: () => setReview(null), onError: notify.error },
            )
          }
          onClose={() => setReview(null)}
        />
      )}
    </>
  );
}

/** The tools an app adds, with what each one does. */
export function AppTools({ version }: { version: AppVersion }) {
  const t = useTranslations("apps");
  const locale = useLocale();
  if (version.tools.length === 0) return null;
  return (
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
  const tips = useTranslations("tips");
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
            <Explained info={tips("appBack")}>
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
            </Explained>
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
  const sure = useSure();
  const clear = useClearAppSecret();
  const [editing, setEditing] = useState(false);
  const label = localized(secret.label, locale);
  const action = secret.set ? t("replace") : t("enter");
  return (
    <div className="flex flex-wrap items-center gap-2">
      <div className="words">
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
          onClick={() =>
            void sure("appSecret", { name: label }, () =>
              clear.mutate({ app_id: appId, name: secret.name }, { onError: notify.error }),
            )
          }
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
