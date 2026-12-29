"use client";

import { Button, Switch, Tabs, useMantineColorScheme } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { useMergedRef } from "@mantine/hooks";
import { IconDeviceDesktop, IconLogout, IconMapPin, IconMoon, IconSun } from "@tabler/icons-react";
import { cityOf, sameHours } from "@bragnan/client/timeZone";
import { useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { Fragment, useEffect, useRef, useState } from "react";
import { useLogout, useMe, useRevokeSession, useSessions, useUpdateMe } from "@/lib/api";
import { useDeviceZone, useMoveSchedules } from "@/lib/deviceZone";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { setLocaleCookie } from "@/lib/locale";
import { setPointerLight, usePointerLight } from "@/lib/pointerLight";
import { tour, useGuide } from "@/lib/guide";
import { HomeLayout } from "@/components/layouts/HomeLayout";
import { canKeep, keeps, setKeeps, useOffline } from "@/lib/offline/device";
import { CARD_HOURS, useCardHours, useHologram } from "@/lib/preferences";
import { sectionsFor } from "@/lib/access";
import { firstSection } from "@/lib/routes";
import type { SectionsPanelId } from "@/lib/settingsTabs";
import { useFades } from "@/lib/fades";
import { usePhone } from "@/lib/screen";
import { usePanelPage, usePanelPlace, useScrollMemoryAround } from "@/lib/scrollMemory";
import { useUi, usePanelRoute } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { useSure } from "@/lib/useSure";
import { NameFields, type PersonName } from "../NameFields";
import { DeviceIcon } from "../DeviceIcon";
import { DisabledReason, InfoBadge } from "../Explain";
import { RoleNotice } from "../RoleNotice";
import { AutomationCareSettings } from "./AutomationCareSettings";
import { BackupsSettings } from "./BackupsSettings";
import { BrowserSettings } from "./BrowserSettings";
import { BrowserSites } from "./BrowserSites";
import { VoiceModelsSettings, VoiceSettings } from "./VoiceSettings";
import { BudgetsSettings, InstanceLimitsSettings } from "./BudgetsSettings";
import { DevicePairing } from "./DevicePairing";
import { EmbeddingsSettings } from "./EmbeddingsSettings";
import { ModelsSettings, SharedModelsSettings } from "./ModelsSettings";
import { NotificationsSettings } from "./NotificationsSettings";
import { PeopleSettings } from "./PeopleSettings";
import { PermissionsSettings } from "./PermissionsSettings";
import { PasswordSettings } from "./PasswordSettings";
import { SecuritySettings } from "./SecuritySettings";
import { AccountsSettings } from "./AccountsSettings";
import { MyRole, RolesSettings } from "./RolesSettings";
import { AnswerLinks } from "./AnswerLinks";
import { ApiTokens } from "./ApiTokens";
import { AvatarSettings } from "./AvatarSettings";
import { PublicApps } from "./apps/PublicApp";
import { AuditLog } from "./AuditLog";
import { AppsSettings } from "./AppsSettings";
import { Passkeys } from "./Passkeys";
import { SingleSignOn } from "./SingleSignOn";
import { InstallCountAsk } from "./InstallCount";
import { InstanceSettings } from "./InstanceSettings";
import { MailSettings } from "./MailSettings";
import { CalendarSettings } from "./CalendarSettings";
import { BankSettings } from "./BankSettings";
import { HealthDataSettings } from "./HealthDataSettings";
import { ContactSettings } from "./ContactSettings";
import { AddressesAdmin } from "./AddressesAdmin";
import { DomainsSettings } from "./DomainsSettings";
import { MyAddresses } from "./MyAddresses";
import { ChatsSettings } from "./ChatsSettings";
import { ComputersSettings } from "./ComputersSettings";
import { ConnectionsSettings } from "./ConnectionsSettings";
import { DrivesSettings } from "./DrivesSettings";
import { ImportSettings } from "./ImportSettings";
import { BriefSettings } from "./BriefSettings";
import { LearningSettings } from "./LearningSettings";
import { CorrectionsSettings } from "./CorrectionsSettings";
import { GoOnAloneSettings } from "./GoOnAloneSettings";
import { SortFilesSettings } from "./SortFilesSettings";
import { TasksAloneSettings } from "./TasksAloneSettings";
import { TogetherSettings } from "./TogetherSettings";
import { AdviceSettings } from "./AdviceSettings";
import { UrgentSettings } from "./UrgentSettings";
import { MemoryTidySettings } from "./MemoryTidySettings";
import { TopicsFiling } from "./TopicsFiling";
import { LocalModelsSettings } from "./LocalModelsSettings";
import { ApisSettings } from "./ApisSettings";
import { McpSettings } from "./McpSettings";
import { SharedWaysOutSettings, WaysOutSettings } from "./WaysOutSettings";
import { TrainingSettings } from "./TrainingSettings";
import { WorkshopSettings } from "./WorkshopSettings";
import { KitsSettings } from "./KitsSettings";
import { AutonomySettings } from "./AutonomySettings";
import {
  ChatAppsSettings,
  NetworkSettings,
  RetentionSettings,
  ServicesSettings,
  SignOnSettings,
} from "./OptionsSettings";
import { OutgoingSettings } from "./OutgoingSettings";
import { StorageLocations, StorageSettings } from "./StorageSettings";
import { ServerSettings } from "./ServerSettings";
import { ServerWorkSettings } from "./ServerWorkSettings";
import { SubscriptionSettings } from "./SubscriptionSettings";
import { SupportSettings } from "./SupportSettings";
import { UpdatesSettings } from "./UpdatesSettings";
import { FeaturesSettings } from "./FeaturesSettings";
import { GithubAppSettings, GithubSettings } from "./GithubSettings";
import { SectionsList } from "./SectionsList";
import { PanelSkeleton } from "./ui";
import { Select } from "../Select";
import { LanguageSelect } from "../LanguageSelect";
import { TimeZoneSelect } from "../TimeZoneSelect";

const THEME_ICONS = {
  system: <IconDeviceDesktop size={16} aria-hidden="true" />,
  light: <IconSun size={16} aria-hidden="true" />,
  dark: <IconMoon size={16} aria-hidden="true" />,
};

/** Every section by id; the setup assistant shows them step by step. */
export const sections: Record<string, React.ComponentType> = {
  general: General,
  security: Security,
  sessions: Sessions,
  notifications: NotificationsSettings,
  chats: ChatsSettings,
  computers: ComputersSettings,
  connections: ConnectionsSettings,
  apis: ApisSettings,
  waysOut: WaysOutSettings,
  workshop: WorkshopSettings,
  training: TrainingSettings,
  mcp: McpSettings,
  import: ImportSettings,
  backups: BackupsSettings,
  people: PeopleSettings,
  support: SupportSettings,
  agent: Agent,
  brief: BriefSettings,
  models: ModelsSettings,
  voice: VoiceSettings,
  budgets: BudgetsSettings,
  permissions: PermissionsSettings,
  storage: StorageSettings,
  drives: DrivesSettings,
  github: GithubSettings,
  email: MailSettings,
  calendars: CalendarSettings,
  contacts: ContactSettings,
  bank: BankSettings,
  healthData: HealthDataSettings,
  addresses: MyAddresses,
  instance: InstanceSettings,
  providers: SharedModelsSettings,
  limits: InstanceLimitsSettings,
  localModels: LocalModelsSettings,
  voices: VoiceModelsSettings,
  memory: EmbeddingsSettings,
  apps: AppsSettings,
  kits: KitsSettings,
  features: FeaturesSettings,
  services: ServicesSettings,
  chatApps: ChatAppsSettings,
  githubApp: GithubAppSettings,
  locations: StorageLocations,
  outgoing: OutgoingSettings,
  domains: DomainsSettings,
  addressDomain: AddressesAdmin,
  server: ServerSettings,
  work: ServerWorkSettings,
  retention: RetentionSettings,
  network: NetworkSettings,
  sharedWaysOut: SharedWaysOutSettings,
  updates: UpdatesSettings,
  members: AccountsSettings,
  subscription: SubscriptionSettings,
  roles: RolesSettings,
  autonomy: AutonomySettings,
  signOn: SignOnSettings,
  audit: AuditLog,
};

/**
 * Sections on the left, one at a time. On a phone, the list of them, then the section that was opened, whose
 * way back is in the head of the window (PanelHost).
 */
export function SectionsPanel({ panel }: { panel: SectionsPanelId }) {
  const t = useTranslations("settings");
  const tr = useTranslations("roles");
  const phone = usePhone();
  const { data: me } = useMe();
  const tabs = sectionsFor(me).filter((tab) => tab.panel === panel);
  const { section, list: atList } = usePanelRoute(panel);
  const go = useUi((s) => s.go);
  const inList = phone && !!atList;
  usePanelPage(1, inList ? "sections" : section);
  const shown = tabs.some((tab) => tab.id === section);
  const first = tabs[0]?.id;
  // Administration opens on its first section, which this role may not have: on the first it has.
  const elsewhere = !shown && section === firstSection(panel) && first;
  // A wide screen has a section open beside the list: the address is the one of that section.
  const opens = elsewhere || (atList && !phone && section);
  useEffect(() => {
    if (opens && !inList) go({ panel, section: opens }, { replace: true });
  }, [opens, inList, go, panel]);
  const guided = useGuide((g) => g.steps.length > 0);
  const place = useScrollMemoryAround<HTMLSpanElement>(usePanelPlace(panel), !guided);
  const list = useRef<HTMLDivElement>(null);
  const fades = useFades<HTMLDivElement>();
  const listRef = useMergedRef(list, fades);
  // The section on screen is in sight in the list, also after a reload or from a link.
  useEffect(() => {
    list.current
      ?.querySelector('[role="tab"][aria-selected="true"]')
      ?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [section, phone]);
  const about = !shown && <p className="m-0 min-w-0 flex-1 text-sm text-muted">{tr("notice.admin")}</p>;
  const open = ({ id, uses }: (typeof tabs)[number]) => {
    const Section = sections[id]!;
    return (
      <>
        <span hidden ref={place} />
        {panel === "admin" && <InstallCountAsk />}
        <RoleNotice capability={uses} />
        <Section />
      </>
    );
  };
  if (inList)
    return (
      <>
        <span hidden ref={place} />
        {panel === "admin" && <InstallCountAsk />}
        <SectionsList panel={panel} tabs={tabs} last={section} />
      </>
    );
  if (phone)
    return about || <Fragment key={section}>{open(tabs.find((tab) => tab.id === section)!)}</Fragment>;
  return (
    <Tabs
      className="panel-columns"
      value={section}
      onChange={(id) => id && go({ panel, section: id })}
      variant="pills"
      radius="md"
      // A section loads (and refreshes) when it is shown, not every section when the panel opens.
      keepMounted={false}
      orientation="vertical"
      classNames={{ panel: "panel-column min-w-0 ps-5" }}
      styles={{
        // Names may take two lines: in some languages they are twice as long as in English.
        tabLabel: { textAlign: "start", overflowWrap: "break-word", minWidth: 0 },
        tab: { padding: "7px 12px", fontSize: 13, whiteSpace: "normal", lineHeight: 1.3 },
        list: { width: 220, gap: 2 },
      }}
    >
      <Tabs.List
        ref={listRef}
        aria-label={t(`sectionsOf.${panel}`)}
        className="panel-sections fades shrink-0 border-e border-line pe-4"
      >
        {tabs.map(({ id, icon: Icon, group }, i) => (
          <Fragment key={id}>
            {group !== tabs[i - 1]?.group && (
              <span
                aria-hidden="true"
                className="px-3 pb-1 pt-3 text-[11px] font-medium text-muted first:pt-0"
              >
                {t(`groups.${group}`)}
              </span>
            )}
            <Tabs.Tab
              value={id}
              data-guide={`section.${id}`}
              leftSection={<Icon size={16} aria-hidden="true" />}
            >
              {t(`tabs.${id}`)}
            </Tabs.Tab>
          </Fragment>
        ))}
      </Tabs.List>
      {about && <div className="min-w-0 flex-1 ps-5">{about}</div>}
      {tabs.map((tab) => (
        <Tabs.Panel key={tab.id} value={tab.id}>
          {open(tab)}
        </Tabs.Panel>
      ))}
    </Tabs>
  );
}

function Security() {
  return (
    <div className="flex flex-col gap-4">
      <PasswordSettings />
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
  const pointerLight = usePointerLight();
  const device = useDeviceZone();
  const moveSchedules = useMoveSchedules();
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

  // Who chooses another time than the one of this device is not asked about it on the home screen.
  const zoneOf = (timezone: string) =>
    timezone === me.user.timezone
      ? {}
      : {
          timezone,
          ...(device && !sameHours(timezone, device) && { preferences: { timezone_kept: device } }),
        };
  const movePlanned = (timezone: string) => void moveSchedules(me.user.timezone, timezone);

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
            icon: THEME_ICONS[v],
          }))}
          onChange={(v) => {
            if (!v) return;
            setColorScheme(v === "system" ? "auto" : (v as "light" | "dark"));
            save({ theme: v });
          }}
          allowDeselect={false}
          mb="sm"
        />
        <LanguageSelect
          value={me.user.locale}
          onChange={(v) =>
            save({ locale: v }, () => {
              setLocaleCookie(v);
              router.refresh();
            })
          }
          mb="sm"
        />
        <Switch
          label={t("settings.pointer.label")}
          description={t("settings.pointer.help")}
          checked={pointerLight}
          onChange={(e) => setPointerLight(e.currentTarget.checked)}
          mb="sm"
        />
        <HomeLayout />
        <HologramSwitch />
        <OfflineSwitch />
        <CardHours />
      </section>
      <ProfileForm
        key={`${me.user.first_name}|${me.user.last_name}`}
        initialName={{ first: me.user.first_name, last: me.user.last_name }}
        initialTz={me.user.timezone}
        errors={errs}
        pending={update.isPending}
        onSave={(name, timezone) =>
          save({ first_name: name.first, last_name: name.last, ...zoneOf(timezone) }, () =>
            movePlanned(timezone),
          )
        }
        onZone={(timezone) => save({ timezone }, () => movePlanned(timezone))}
      />
      <MyRole />
    </div>
  );
}

/** Whether the sphere projects what the assistant is doing, above it. */
function HologramSwitch() {
  const t = useTranslations("settings.hologram");
  const [on, setOn] = useHologram();
  return (
    <Switch
      label={t("label")}
      description={t("help")}
      checked={on}
      onChange={(e) => setOn(e.currentTarget.checked)}
      mb="sm"
      data-testid="hologram-switch"
    />
  );
}

/** Whether this device opens the app, and what was read on it, without a connection (ADR-0245). */
function OfflineSwitch() {
  const t = useTranslations("settings.offline");
  // The choice is this device's: it is read again when it changes.
  useOffline((s) => s.changes);
  const able = canKeep();
  return (
    <DisabledReason reason={able ? null : t("unable")} className="block">
      <Switch
        label={t("label")}
        description={t("help")}
        checked={keeps()}
        disabled={!able}
        onChange={(e) => void setKeeps(e.currentTarget.checked)}
        mb="sm"
        data-testid="offline-switch"
      />
    </DisabledReason>
  );
}

/** How long the card of a request that ended stays beside the sphere, once its answer was read. */
function CardHours() {
  const t = useTranslations("cards.keep");
  const [hours, setHours] = useCardHours();
  return (
    <Select
      label={t("label")}
      description={t("about")}
      value={String(hours)}
      data={CARD_HOURS.map((h) => ({ value: String(h), label: t(`hours.h${h}`) }))}
      onChange={(v) => v && setHours(Number(v))}
      allowDeselect={false}
    />
  );
}

function ProfileForm(props: {
  initialName: PersonName;
  initialTz: string;
  errors: Record<string, string>;
  pending: boolean;
  onSave: (name: PersonName, tz: string) => void;
  onZone: (tz: string) => void;
}) {
  const t = useTranslations();
  const [name, setName] = useState(props.initialName);
  const [tz, setTz] = useState(props.initialTz);
  // Changed elsewhere (the question of the home screen, the button below): the names being written stay.
  const [savedTz, setSavedTz] = useState(props.initialTz);
  if (savedTz !== props.initialTz) {
    setSavedTz(props.initialTz);
    setTz(props.initialTz);
  }
  return (
    <section className="rounded-2xl border border-line bg-bg p-4">
      <AvatarSettings />
      <div className="mb-3">
        <NameFields name={name} onChange={setName} errors={props.errors} />
      </div>
      <TimeZoneSelect
        label={t("settings.timezone")}
        value={tz}
        onChange={setTz}
        error={props.errors.timezone}
        mb="xs"
      />
      <DeviceZone chosen={tz} pending={props.pending} onTake={props.onZone} />
      <Button onClick={() => props.onSave(name, tz)} loading={props.pending}>
        {t("common.save")}
      </Button>
    </section>
  );
}

/** The time zone of this device, under the list: the same, or the button that takes it. */
function DeviceZone(props: { chosen: string; pending: boolean; onTake: (tz: string) => void }) {
  const t = useTranslations("settings.deviceZone");
  const device = useDeviceZone();
  if (!device) return null;
  if (sameHours(props.chosen, device)) return <p className="m-0 mb-3 text-xs text-muted">{t("same")}</p>;
  return (
    <div className="mb-3 flex flex-wrap items-center gap-x-3 gap-y-2" data-testid="device-zone">
      <p className="m-0 text-xs text-muted">{t("here", { place: cityOf(device) })}</p>
      <Button
        size="xs"
        variant="light"
        leftSection={<IconMapPin size={14} aria-hidden="true" />}
        loading={props.pending}
        onClick={() => props.onTake(device)}
      >
        {t("take")}
      </Button>
    </div>
  );
}

function Agent() {
  const { data: me } = useMe();
  if (!me) return <PanelSkeleton />;
  return (
    <div className="flex flex-col gap-4">
      <GuideAndSetup />
      <TopicsFiling />
      <TasksAloneSettings />
      <GoOnAloneSettings />
      <AdviceSettings />
      <UrgentSettings />
      <TogetherSettings />
      <AutomationCareSettings />
      <MemoryTidySettings />
      <SortFilesSettings />
      <CorrectionsSettings />
      <LearningSettings />
      <BrowserSites />
      <BrowserSettings />
    </div>
  );
}

/** Replays the guide or opens the onboarding; not from inside the onboarding, where this is a step. */
function GuideAndSetup() {
  const t = useTranslations();
  const startGuide = useGuide((s) => s.start);
  const closePanel = useUi((s) => s.closePanel);
  const setOnboardingOpen = useUi((s) => s.setOnboardingOpen);
  const onboarding = useUi((s) => s.onboardingOpen);
  if (onboarding) return null;
  return (
    <section className="flex max-w-md flex-wrap gap-2 rounded-2xl border border-line bg-bg p-4">
      <Button variant="default" onClick={() => startGuide(tour)}>
        {t("settings.replayGuide")}
      </Button>
      <Button
        variant="default"
        onClick={() => {
          closePanel();
          setOnboardingOpen(true);
        }}
      >
        {t("onboarding.open")}
      </Button>
    </section>
  );
}

function Sessions() {
  const t = useTranslations();
  const ago = useRelativeTime();
  const { data, isLoading, error, refetch } = useSessions();
  const sure = useSure();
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
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="m-0 text-sm text-muted">{t("settings.sessionsIntro")}</p>
        <DevicePairing />
      </div>
      <ul className="m-0 list-none divide-y divide-line p-0" aria-label={t("pairing.devices")}>
        {data?.map((s) => (
          <li key={s.id} className="flex items-center gap-3 py-3">
            <DeviceIcon name={s.device_name ?? s.user_agent} size={20} />
            <div className="min-w-0 flex-1">
              <b className="block truncate text-[13px] font-medium">
                {s.device_name ?? s.user_agent ?? t("settings.unknownDevice")}
              </b>
              <small className="block text-[11px] text-muted">
                {t.has(`pairing.kinds.${s.kind}`) ? t(`pairing.kinds.${s.kind}`) : s.kind} ·{" "}
                {t("settings.lastSeen", { date: ago(s.last_seen_at) })}
              </small>
            </div>
            {s.current ? (
              <InfoBadge info={t("settings.currentDeviceInfo")} variant="light">
                {t("settings.currentDevice")}
              </InfoBadge>
            ) : (
              <Button
                size="xs"
                variant="default"
                loading={revoke.isPending && revoke.variables === s.id}
                onClick={() => void sure("session", {}, () => revoke.mutate(s.id))}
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
      <AnswerLinks />
      <PublicApps />
    </div>
  );
}
