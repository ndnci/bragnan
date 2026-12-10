"use client";

import { Badge, Button, Select, Tabs, TextInput, useMantineColorScheme } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useMediaQuery } from "@mantine/hooks";
import { IconDevices, IconLogout } from "@tabler/icons-react";
import { localeNames, locales } from "@bragnan/i18n";
import { useFormatter, useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useState } from "react";
import { useLogout, useMe, useRevokeSession, useSessions, useUpdateMe } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { setLocaleCookie } from "@/lib/locale";
import { settingsTabs, type SectionsPanelId } from "@/lib/settingsTabs";
import { useUi } from "@/lib/store";
import { BrowserSettings } from "./BrowserSettings";
import { VoiceSettings } from "./VoiceSettings";
import { BudgetsSettings } from "./BudgetsSettings";
import { DevicePairing } from "./DevicePairing";
import { EmbeddingsSettings } from "./EmbeddingsSettings";
import { ModelsSettings } from "./ModelsSettings";
import { NotificationsSettings } from "./NotificationsSettings";
import { PeopleSettings } from "./PeopleSettings";
import { PermissionsSettings } from "./PermissionsSettings";
import { SecuritySettings } from "./SecuritySettings";
import { ApiTokens } from "./ApiTokens";
import { Passkeys } from "./Passkeys";
import { SingleSignOn } from "./SingleSignOn";
import { InstanceSettings } from "./InstanceSettings";
import { MailSettings } from "./MailSettings";
import { ChatsSettings } from "./ChatsSettings";
import { ConnectionsSettings } from "./ConnectionsSettings";
import { McpSettings } from "./McpSettings";
import { StorageLocations, StorageSettings } from "./StorageSettings";
import { UpdatesSettings } from "./UpdatesSettings";
import { PanelSkeleton } from "./ui";

/** Every section by id; the setup assistant shows them step by step. */
export const sections: Record<string, React.ComponentType> = {
  general: General,
  security: Security,
  sessions: Sessions,
  notifications: NotificationsSettings,
  chats: ChatsSettings,
  connections: ConnectionsSettings,
  mcp: McpSettings,
  people: PeopleSettings,
  agent: Agent,
  models: ModelsSettings,
  voice: VoiceSettings,
  budgets: BudgetsSettings,
  permissions: PermissionsSettings,
  storage: StorageSettings,
  email: MailSettings,
  instance: InstanceSettings,
  memory: EmbeddingsSettings,
  locations: StorageLocations,
  updates: UpdatesSettings,
};

export default function SettingsPanel() {
  return <SectionsPanel panel="settings" />;
}

/** Sections on the left (across the top on small screens), one panel at a time. */
export function SectionsPanel({ panel }: { panel: SectionsPanelId }) {
  const t = useTranslations("settings");
  // A notification or the search may open a given section (e.g. the test notification opens Notifications).
  const settingsTab = useUi((s) => s.settingsTab);
  const narrow = useMediaQuery("(max-width: 640px)") ?? false;
  const tabs = settingsTabs.filter((tab) => tab.panel === panel);
  const initial = tabs.some((tab) => tab.id === settingsTab) ? settingsTab! : tabs[0]!.id;
  return (
    <Tabs
      key={initial}
      defaultValue={initial}
      variant="pills"
      radius="md"
      // A section loads (and refreshes) when it is shown, not every section when the panel opens.
      keepMounted={false}
      orientation={narrow ? "horizontal" : "vertical"}
      classNames={{ panel: narrow ? "pt-4" : "min-w-0 pl-5" }}
      styles={narrow ? undefined : { tabLabel: { textAlign: "start" }, list: { width: 200, gap: 4 } }}
    >
      <Tabs.List
        aria-label={t(`sectionsOf.${panel}`)}
        className={
          narrow ? "flex-nowrap overflow-x-auto pb-1" : "shrink-0 self-start border-r border-line pr-4"
        }
      >
        {tabs.map(({ id, icon: Icon }) => (
          <Tabs.Tab
            key={id}
            value={id}
            leftSection={<Icon size={16} aria-hidden="true" />}
            className={narrow ? "shrink-0" : undefined}
          >
            {t(`tabs.${id}`)}
          </Tabs.Tab>
        ))}
      </Tabs.List>
      {tabs.map(({ id }) => {
        const Section = sections[id]!;
        return (
          <Tabs.Panel key={id} value={id}>
            <Section />
          </Tabs.Panel>
        );
      })}
    </Tabs>
  );
}

function Security() {
  return (
    <div className="flex flex-col gap-4">
      <SecuritySettings />
      <Passkeys />
      <SingleSignOn />
    </div>
  );
}

function General() {
  const t = useTranslations();
  const { data: me } = useMe();
  const update = useUpdateMe();
  const router = useRouter();
  const { setColorScheme } = useMantineColorScheme();
  if (!me) return <PanelSkeleton />;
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
  if (!me) return <PanelSkeleton />;
  return (
    <div className="flex flex-col gap-4">
      <AgentForm key={me.agent?.name ?? ""} initialName={me.agent?.name ?? ""} />
      <BrowserSettings />
    </div>
  );
}

function AgentForm({ initialName }: { initialName: string }) {
  const t = useTranslations();
  const update = useUpdateMe();
  const setGuideStep = useUi((s) => s.setGuideStep);
  const closePanel = useUi((s) => s.closePanel);
  const setOnboardingOpen = useUi((s) => s.setOnboardingOpen);
  const onboarding = useUi((s) => s.onboardingOpen);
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
        {/* Not from inside the assistant itself, where this section is a step. */}
        {!onboarding && (
          <Button
            variant="default"
            onClick={() => {
              closePanel();
              setGuideStep(0);
            }}
          >
            {t("settings.replayGuide")}
          </Button>
        )}
        {!onboarding && (
          <Button
            variant="default"
            onClick={() => {
              closePanel();
              setOnboardingOpen(true);
            }}
          >
            {t("onboarding.open")}
          </Button>
        )}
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
  if (isLoading) return <PanelSkeleton />;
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
    <div className="flex flex-col gap-4">
      <p className="m-0 text-sm text-muted">{t("settings.sessionsIntro")}</p>
      <DevicePairing />
      <ul className="m-0 list-none divide-y divide-line p-0" aria-label={t("pairing.devices")}>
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
        className="self-start"
        variant="light"
        color="red"
        leftSection={<IconLogout size={16} />}
        loading={logout.isPending}
        onClick={() => logout.mutate()}
      >
        {t("settings.logout")}
      </Button>
      <ApiTokens />
    </div>
  );
}
