"use client";

import { Button, SegmentedControl, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconBrandGithub,
  IconExternalLink,
  IconPlugConnected,
  IconPlus,
  IconRefresh,
  IconTrash,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { Notice } from "@/components/Notice";
import { useCan } from "@/lib/access";
import {
  githubManifestUrl,
  goToSignIn,
  useConnectGithub,
  useDisconnectGithub,
  useGithub,
  useGithubAdmin,
  useMe,
  useRefreshGithub,
  useRemoveGithubApp,
  useTestGithubApp,
  type GithubInstallation,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { DisabledReason, InfoBadge, Explained } from "../Explain";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

/** GitHub logins and organization names: letters, digits and single hyphens. */
const LOGIN = /^[A-Za-z0-9](?:-?[A-Za-z0-9])*$/;

/** Administration → GitHub (ADR-0078): the instance's one GitHub App, made from a manifest. */
export function GithubAppSettings() {
  const t = useTranslations("github");
  const tc = useTranslations();
  const { data, isLoading, error, refetch } = useGithubAdmin();
  if (isLoading) return <ListSkeleton rows={2} />;
  if (error || !data)
    return (
      <div className="flex items-center gap-3 text-sm">
        {errorMessage(error, tc)}
        <Button size="xs" variant="default" onClick={() => refetch()}>
          {tc("common.retry")}
        </Button>
      </div>
    );
  const blocked = data.webhooks_blocked === "not_https" || data.webhooks_blocked === "local_address";
  return (
    <div className="flex flex-col gap-4">
      {data.app ? <AppCard /> : <CreateApp defaultName={data.default_name} />}
      {blocked && (
        <Alert color="yellow" title={t("admin.webhooksOff")}>
          {t(`admin.webhooksBlocked.${data.webhooks_blocked}`)}
        </Alert>
      )}
    </div>
  );
}

function CreateApp({ defaultName }: { defaultName: string }) {
  const t = useTranslations("github.admin");
  const [owner, setOwner] = useState<"personal" | "organization">("personal");
  const [organization, setOrganization] = useState("");
  const [name, setName] = useState(defaultName);
  const orgError =
    owner === "organization" && organization.trim() !== "" && !LOGIN.test(organization.trim())
      ? t("organizationInvalid")
      : null;
  const ready =
    name.trim().length > 0 && (owner === "personal" || (organization.trim() !== "" && orgError === null));
  return (
    <Card id="github-app-create" title={t("createTitle")} intro={t("createIntro")}>
      <div className="flex flex-col gap-3">
        <div className="flex flex-col gap-1">
          <span className="text-sm font-medium">{t("owner")}</span>
          <SegmentedControl
            value={owner}
            onChange={(v) => setOwner(v as "personal" | "organization")}
            data={[
              { value: "personal", label: t("ownerPersonal") },
              { value: "organization", label: t("ownerOrganization") },
            ]}
            className="self-start"
          />
        </div>
        {owner === "organization" && (
          <TextInput
            label={t("organization")}
            description={t("organizationHelp")}
            value={organization}
            onChange={(e) => setOrganization(e.currentTarget.value)}
            error={orgError}
            autoComplete="off"
            spellCheck={false}
          />
        )}
        <TextInput
          label={t("name")}
          description={t("nameHelp")}
          value={name}
          maxLength={34}
          onChange={(e) => setName(e.currentTarget.value)}
        />
        <ol className="m-0 flex list-decimal flex-col gap-1 ps-5 text-xs text-muted">
          <li>{t("steps.one")}</li>
          <li>{t("steps.two")}</li>
          <li>{t("steps.three")}</li>
        </ol>
        <DisabledReason reason={ready ? null : t("createNeeds")} className="inline-flex self-start">
          <Button
            component="a"
            href={ready ? githubManifestUrl(owner, organization.trim(), name.trim()) : undefined}
            disabled={!ready}
            leftSection={<IconBrandGithub size={16} aria-hidden="true" />}
          >
            {t("create")}
          </Button>
        </DisabledReason>
      </div>
    </Card>
  );
}

function AppCard() {
  const tips = useTranslations("tips");
  const t = useTranslations("github.admin");
  const notify = useNotify();
  const { data } = useGithubAdmin();
  const test = useTestGithubApp();
  const remove = useRemoveGithubApp();
  const ago = useRelativeTime();
  const app = data?.app;
  if (!app) return null;
  return (
    <Card
      id="github-app"
      title={app.name}
      intro={t("appIntro")}
      actions={
        <InfoBadge
          info={app.webhooks ? t("webhooksOnInfo") : t("webhooksOffInfo")}
          variant="dot"
          color={app.webhooks ? "teal" : "yellow"}
        >
          {app.webhooks ? t("webhooksOn") : t("webhooksOff")}
        </InfoBadge>
      }
    >
      <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
        <dt className="text-muted">{t("ownedBy")}</dt>
        <dd className="m-0">
          {app.owner_login} · {t(app.owner_type === "Organization" ? "ownerOrganization" : "ownerPersonal")}
        </dd>
        <dt className="text-muted">{t("created")}</dt>
        <dd className="m-0">{ago(app.created_at)}</dd>
      </dl>
      <div className="flex flex-wrap gap-2">
        <Explained info={tips("github.test")}>
          <Button
            size="xs"
            variant="default"
            leftSection={<IconRefresh size={14} aria-hidden="true" />}
            loading={test.isPending}
            onClick={() =>
              test.mutate(undefined, {
                onSuccess: (r) => (r.ok ? notify.saved(t("testOk")) : notify.warn(t("testFailed"))),
                onError: notify.error,
              })
            }
          >
            {t("test")}
          </Button>
        </Explained>
        <Button
          size="xs"
          variant="default"
          component="a"
          href={app.html_url}
          target="_blank"
          rel="noopener noreferrer"
          leftSection={<IconExternalLink size={14} aria-hidden="true" />}
        >
          {t("openOnGithub")}
        </Button>
        <Button
          size="xs"
          variant="subtle"
          color="red"
          leftSection={<IconTrash size={14} aria-hidden="true" />}
          loading={remove.isPending}
          onClick={async () => {
            const asked = { message: t("removeConfirm", { name: app.name }), confirmLabel: t("remove") };
            if (!(await confirmAction(asked))) return;
            remove.mutate(undefined, { onSuccess: () => notify.saved(t("removed")), onError: notify.error });
          }}
        >
          {t("remove")}
        </Button>
      </div>
      <p className="m-0 text-xs text-muted">{t("removeHelp")}</p>
    </Card>
  );
}

/** My Bragnan → GitHub: the person's own connection, and where the app is installed. */
export function GithubSettings() {
  const t = useTranslations("github");
  const tc = useTranslations();
  const admin = useCan("connections");
  const { data, isLoading, error, refetch } = useGithub();
  const openSettings = useUi((s) => s.openSettings);
  if (isLoading) return <ListSkeleton rows={2} />;
  if (error || !data)
    return (
      <div className="flex items-center gap-3 text-sm">
        {errorMessage(error, tc)}
        <Button size="xs" variant="default" onClick={() => refetch()}>
          {tc("common.retry")}
        </Button>
      </div>
    );
  if (!data.app)
    return (
      <Card id="github-title" title={t("title")} intro={t("intro")}>
        <Empty>{admin ? t("notSetUpAdmin") : t("notSetUp")}</Empty>
        {admin && (
          <div>
            <Button size="xs" variant="default" onClick={() => openSettings("githubApp")}>
              {t("setUp")}
            </Button>
          </div>
        )}
      </Card>
    );
  return (
    <div className="flex flex-col gap-4">
      <Account />
      {data.account && (
        <Card
          id="github-installations"
          title={t("installations.title")}
          intro={t("installations.intro")}
          actions={
            <Button
              size="xs"
              variant="default"
              component="a"
              href={data.app.install_url}
              leftSection={<IconPlus size={14} aria-hidden="true" />}
            >
              {t("installations.add")}
            </Button>
          }
        >
          {data.installations.length === 0 ? (
            <Empty>{t("installations.empty")}</Empty>
          ) : (
            <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("installations.title")}>
              {data.installations.map((i) => (
                <InstallationRow key={i.installation_id} installation={i} />
              ))}
            </ul>
          )}
        </Card>
      )}
    </div>
  );
}

function Account() {
  const tips = useTranslations("tips");
  const t = useTranslations("github");
  const notify = useNotify();
  const ago = useRelativeTime();
  const { data } = useGithub();
  const connect = useConnectGithub();
  const refresh = useRefreshGithub();
  const disconnect = useDisconnectGithub();
  const account = data?.account;
  const signIn = () =>
    connect.mutate(undefined, { onSuccess: (r) => goToSignIn(r.url), onError: notify.error });
  if (!account)
    return (
      <Card id="github-title" title={t("title")} intro={t("intro")}>
        <ul className="m-0 flex list-disc flex-col gap-1 ps-5 text-xs text-muted">
          <li>{t("can.read")}</li>
          <li>{t("can.write")}</li>
          <li>{t("can.apps")}</li>
          <li>{t("can.events")}</li>
        </ul>
        <div>
          <Button
            leftSection={<IconBrandGithub size={16} aria-hidden="true" />}
            loading={connect.isPending}
            onClick={signIn}
          >
            {t("connect")}
          </Button>
        </div>
      </Card>
    );
  const active = account.status === "active";
  return (
    <Card
      id="github-title"
      title={t("title")}
      intro={t("intro")}
      actions={
        <InfoBadge
          info={t(active ? "statusInfo.active" : "statusInfo.needs_reconnect")}
          variant="dot"
          color={active ? "teal" : "red"}
        >
          {t(active ? "status.active" : "status.needs_reconnect")}
        </InfoBadge>
      }
    >
      <div className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
        <IconBrandGithub size={20} className="mt-0.5 self-start text-accent" aria-hidden="true" />
        <div className="min-w-[12rem] flex-1">
          <b className="block truncate text-[13px] font-medium">{account.login}</b>
          {account.synced_at && (
            <small className="block text-[11px] text-muted">
              {t("synced", { date: ago(account.synced_at) })}
            </small>
          )}
          {!active && <Notice className="mt-1.5">{t("reconnectHelp")}</Notice>}
        </div>
        <div className="flex flex-wrap gap-2">
          {active ? (
            <Explained info={tips("github.refresh")}>
              <Button
                size="xs"
                variant="default"
                leftSection={<IconRefresh size={14} aria-hidden="true" />}
                loading={refresh.isPending}
                onClick={() =>
                  refresh.mutate(undefined, {
                    onSuccess: () => notify.saved(t("refreshed")),
                    onError: notify.error,
                  })
                }
              >
                {t("refresh")}
              </Button>
            </Explained>
          ) : (
            <Button
              size="xs"
              leftSection={<IconPlugConnected size={14} aria-hidden="true" />}
              loading={connect.isPending}
              onClick={signIn}
            >
              {t("reconnect")}
            </Button>
          )}
          <Button
            size="xs"
            variant="subtle"
            color="red"
            loading={disconnect.isPending}
            onClick={async () => {
              const asked = {
                message: t("disconnectConfirm", { login: account.login }),
                confirmLabel: t("disconnect"),
              };
              if (!(await confirmAction(asked))) return;
              disconnect.mutate(undefined, {
                onSuccess: () => notify.saved(t("disconnected")),
                onError: notify.error,
              });
            }}
          >
            {t("disconnect")}
          </Button>
        </div>
      </div>
    </Card>
  );
}

function InstallationRow({ installation: i }: { installation: GithubInstallation }) {
  const t = useTranslations("github.installations");
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <IconBrandGithub size={18} className="mt-0.5 self-start text-muted" aria-hidden="true" />
      <div className="min-w-[12rem] flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <b className="truncate text-[13px] font-medium">{i.account_login}</b>
          {i.suspended && (
            <InfoBadge info={t("suspendedInfo")} size="sm" variant="dot" color="yellow">
              {t("suspended")}
            </InfoBadge>
          )}
        </div>
        <small className="block text-[11px] text-muted">
          {t(i.account_type === "Organization" ? "organization" : "personal")} ·{" "}
          {i.repository_selection === "all"
            ? t("allRepositories", { count: i.repositories })
            : t("someRepositories", { count: i.repositories })}
        </small>
      </div>
      <Button
        size="xs"
        variant="default"
        component="a"
        href={i.settings_url}
        target="_blank"
        rel="noopener noreferrer"
        leftSection={<IconExternalLink size={14} aria-hidden="true" />}
      >
        {t("manage")}
      </Button>
    </li>
  );
}
