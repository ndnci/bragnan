"use client";

import { Badge, Button, Loader, Select, Tabs, TextInput, useMantineColorScheme } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import {
  IconBell,
  IconBrain,
  IconCoins,
  IconCpu,
  IconDatabase,
  IconDevices,
  IconLogout,
  IconShieldLock,
  IconUser,
  IconSparkles,
} from "@tabler/icons-react";
import { localeNames, locales } from "@bragnan/i18n";
import { useFormatter, useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { useLogout, useMe, useRevokeSession, useSessions, useUpdateMe } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { setLocaleCookie } from "@/lib/locale";
import { useUi } from "@/lib/store";
import { BudgetsSettings } from "./BudgetsSettings";
import { EmbeddingsSettings } from "./EmbeddingsSettings";
import { ModelsSettings } from "./ModelsSettings";
import { NotificationsSettings } from "./NotificationsSettings";
import { PermissionsSettings } from "./PermissionsSettings";
import { StorageSettings } from "./StorageSettings";

export default function SettingsPanel() {
  const t = useTranslations("settings");
  // A notification may open a given tab (e.g. the test notification opens Notifications).
  const settingsTab = useUi((s) => s.settingsTab);
  return (
    <Tabs key={settingsTab ?? "default"} defaultValue={settingsTab ?? "general"} variant="pills" radius="md">
      <Tabs.List mb="md">
        <Tabs.Tab value="general" leftSection={<IconUser size={16} />}>
          {t("tabs.general")}
        </Tabs.Tab>
        <Tabs.Tab value="agent" leftSection={<IconSparkles size={16} />}>
          {t("tabs.agent")}
        </Tabs.Tab>
        <Tabs.Tab value="models" leftSection={<IconCpu size={16} />}>
          {t("tabs.models")}
        </Tabs.Tab>
        <Tabs.Tab value="budgets" leftSection={<IconCoins size={16} />}>
          {t("tabs.budgets")}
        </Tabs.Tab>
        <Tabs.Tab value="memory" leftSection={<IconBrain size={16} />}>
          {t("tabs.memory")}
        </Tabs.Tab>
        <Tabs.Tab value="storage" leftSection={<IconDatabase size={16} />}>
          {t("tabs.storage")}
        </Tabs.Tab>
        <Tabs.Tab value="notifications" leftSection={<IconBell size={16} />}>
          {t("tabs.notifications")}
        </Tabs.Tab>
        <Tabs.Tab value="permissions" leftSection={<IconShieldLock size={16} />}>
          {t("tabs.permissions")}
        </Tabs.Tab>
        <Tabs.Tab value="sessions" leftSection={<IconDevices size={16} />}>
          {t("tabs.sessions")}
        </Tabs.Tab>
      </Tabs.List>
      <Tabs.Panel value="general">
        <General />
      </Tabs.Panel>
      <Tabs.Panel value="agent">
        <Agent />
      </Tabs.Panel>
      <Tabs.Panel value="models">
        <ModelsSettings />
      </Tabs.Panel>
      <Tabs.Panel value="budgets">
        <BudgetsSettings />
      </Tabs.Panel>
      <Tabs.Panel value="memory">
        <EmbeddingsSettings />
      </Tabs.Panel>
      <Tabs.Panel value="storage">
        <StorageSettings />
      </Tabs.Panel>
      <Tabs.Panel value="notifications">
        <NotificationsSettings />
      </Tabs.Panel>
      <Tabs.Panel value="permissions">
        <PermissionsSettings />
      </Tabs.Panel>
      <Tabs.Panel value="sessions">
        <Sessions />
      </Tabs.Panel>
    </Tabs>
  );
}

function General() {
  const t = useTranslations();
  const { data: me } = useMe();
  const update = useUpdateMe();
  const router = useRouter();
  const { setColorScheme } = useMantineColorScheme();
  if (!me) return <Loader size="sm" />;
  const errs = fieldErrors(update.error, t);

  const save = (body: Parameters<typeof update.mutate>[0], after?: () => void) =>
    update.mutate(body, {
      onSuccess: () => {
        notifications.show({
          message: t("common.saved"),
          color: "accent",
          closeButtonProps: { "aria-label": t("common.close") },
        });
        after?.();
      },
      onError: (e) =>
        notifications.show({
          message: errorMessage(e, t),
          color: "red",
          closeButtonProps: { "aria-label": t("common.close") },
        }),
    });

  return (
    <div className="grid gap-3 md:grid-cols-2">
      <section className="rounded-2xl border border-line bg-bg p-4">
        <h3 className="mb-2 text-[15px] font-semibold">{t("settings.appearance")}</h3>
        <Select
          label={t("settings.theme")}
          value={me.user.theme}
          data={(["system", "light", "dark"] as const).map((v) => ({
            value: v,
            label: t(`settings.themes.${v}`),
          }))}
          onChange={(v) => {
            if (!v) return;
            setColorScheme(v === "system" ? "auto" : (v as "light" | "dark"));
            save({ theme: v });
          }}
          allowDeselect={false}
          mb="sm"
        />
        <Select
          label={t("settings.language")}
          value={me.user.locale}
          data={locales.map((l) => ({ value: l, label: localeNames[l] }))}
          onChange={(v) => {
            if (!v) return;
            save({ locale: v }, () => {
              setLocaleCookie(v);
              router.refresh();
            });
          }}
          allowDeselect={false}
        />
      </section>
      <ProfileForm
        key={`${me.user.display_name}|${me.user.timezone}`}
        initialName={me.user.display_name}
        initialTz={me.user.timezone}
        errors={errs}
        pending={update.isPending}
        onSave={(display_name, timezone) => save({ display_name, timezone })}
      />
    </div>
  );
}

function ProfileForm(props: {
  initialName: string;
  initialTz: string;
  errors: Record<string, string>;
  pending: boolean;
  onSave: (name: string, tz: string) => void;
}) {
  const t = useTranslations();
  const [name, setName] = useState(props.initialName);
  const [tz, setTz] = useState(props.initialTz);
  return (
    <section className="rounded-2xl border border-line bg-bg p-4">
      <TextInput
        label={t("settings.displayName")}
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
        error={props.errors.display_name}
        mb="sm"
      />
      <TextInput
        label={t("settings.timezone")}
        value={tz}
        onChange={(e) => setTz(e.currentTarget.value)}
        error={props.errors.timezone}
        mb="sm"
      />
      <Button onClick={() => props.onSave(name, tz)} loading={props.pending}>
        {t("common.save")}
      </Button>
    </section>
  );
}

function Agent() {
  const { data: me } = useMe();
  if (!me) return <Loader size="sm" />;
  return <AgentForm key={me.agent?.name ?? ""} initialName={me.agent?.name ?? ""} />;
}

function AgentForm({ initialName }: { initialName: string }) {
  const t = useTranslations();
  const update = useUpdateMe();
  const setGuideStep = useUi((s) => s.setGuideStep);
  const closePanel = useUi((s) => s.closePanel);
  const [name, setName] = useState(initialName);
  const errs = fieldErrors(update.error, t);
  return (
    <section className="max-w-md rounded-2xl border border-line bg-bg p-4">
      <TextInput
        label={t("settings.agentName")}
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
        error={errs.agent_name}
        mb="sm"
      />
      <div className="flex flex-wrap gap-2">
        <Button
          loading={update.isPending}
          onClick={() =>
            update.mutate(
              { agent_name: name },
              {
                onSuccess: () =>
                  notifications.show({
                    message: t("common.saved"),
                    color: "accent",
                    closeButtonProps: { "aria-label": t("common.close") },
                  }),
                onError: (e) =>
                  notifications.show({
                    message: errorMessage(e, t),
                    color: "red",
                    closeButtonProps: { "aria-label": t("common.close") },
                  }),
              },
            )
          }
        >
          {t("common.save")}
        </Button>
        <Button
          variant="default"
          onClick={() => {
            closePanel();
            setGuideStep(0);
          }}
        >
          {t("settings.replayGuide")}
        </Button>
      </div>
    </section>
  );
}

function Sessions() {
  const t = useTranslations();
  const format = useFormatter();
  const { data, isLoading, error, refetch } = useSessions();
  const revoke = useRevokeSession();
  const logout = useLogout();
  const router = useRouter();
  if (isLoading) return <Loader size="sm" />;
  if (error)
    return (
      <div className="flex items-center gap-3 text-sm">
        {errorMessage(error, t)}{" "}
        <Button size="xs" variant="default" onClick={() => refetch()}>
          {t("common.retry")}
        </Button>
      </div>
    );
  return (
    <div>
      <p className="mb-3 text-sm text-muted">{t("settings.sessionsIntro")}</p>
      <ul className="divide-y divide-line">
        {data?.map((s) => (
          <li key={s.id} className="flex items-center gap-3 py-3">
            <IconDevices size={20} className="text-accent" aria-hidden="true" />
            <div className="min-w-0 flex-1">
              <b className="block truncate text-[13px] font-medium">
                {s.device_name ?? s.user_agent ?? t("settings.unknownDevice")}
              </b>
              <small className="block text-[11px] text-muted">
                {s.kind} · {t("settings.lastSeen", { date: format.relativeTime(new Date(s.last_seen_at)) })}
              </small>
            </div>
            {s.current ? (
              <Badge variant="light">{t("settings.currentDevice")}</Badge>
            ) : (
              <Button
                size="xs"
                variant="default"
                loading={revoke.isPending && revoke.variables === s.id}
                onClick={() => revoke.mutate(s.id)}
              >
                {t("settings.revoke")}
              </Button>
            )}
          </li>
        ))}
      </ul>
      <Button
        mt="md"
        variant="light"
        color="red"
        leftSection={<IconLogout size={16} />}
        loading={logout.isPending}
        onClick={() => logout.mutate(undefined, { onSettled: () => router.replace("/login") })}
      >
        {t("settings.logout")}
      </Button>
    </div>
  );
}
