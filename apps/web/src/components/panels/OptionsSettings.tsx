"use client";

import { Button, ColorSwatch, useComputedColorScheme } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconAddressBook,
  IconApi,
  IconApps,
  IconVideo,
  IconArrowsExchange,
  IconBellRinging,
  IconBooks,
  IconBrandDiscord,
  IconBrandDropbox,
  IconBrandGoogle,
  IconBrandLine,
  IconBrandMatrix,
  IconBrandMessenger,
  IconBrandSlack,
  IconBrandTeams,
  IconBrandTelegram,
  IconBrandViber,
  IconBrandSignal,
  IconHash,
  IconAt,
  IconBrandNextcloud,
  IconBubbleText,
  IconBulb,
  IconFeather,
  IconBrandWechat,
  IconBrandDingtalk,
  IconBrandWhatsapp,
  IconBrandZulip,
  IconBrandWindows,
  IconBuilding,
  IconCalendar,
  IconCertificate,
  IconChartBar,
  IconClockCheck,
  IconDatabase,
  IconDatabaseExport,
  IconDeviceMobile,
  IconDeviceMobileMessage,
  IconDevices,
  IconFileUpload,
  IconFold,
  IconFolders,
  IconGauge,
  IconId,
  IconLayoutDashboard,
  IconLock,
  IconLogin2,
  IconMail,
  IconMicrophone,
  IconMessages,
  IconPalette,
  IconPlugConnected,
  IconRefresh,
  IconRepeat,
  IconRobotOff,
  IconRoute,
  IconRocket,
  IconSchool,
  IconServer,
  IconTrash,
  IconVault,
  IconWorldSearch,
  IconTelescope,
  IconTimeline,
  type Icon,
  IconUsersGroup,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState, type ReactNode } from "react";
import { opens } from "@/lib/access";
import { useInstanceSettings, useMe, type InstanceSetting } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useHour } from "@/lib/hour";
import { accentOf, accentOn } from "@bragnan/client/accents";
import { layoutOf } from "@/lib/layouts";
import {
  AMOUNTS,
  asLines,
  isHour,
  isOn,
  isService,
  OPTION_CARDS,
  type OptionCardId,
} from "@/lib/instanceOptions";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { LayoutPicture } from "../layouts/LayoutPicture";
import { useLayoutName } from "../layouts/names";
import { InfoBadge } from "../Explain";
import { OptionForm, OptionRemoval } from "./options/OptionForm";
import { SignalLink } from "./options/SignalLink";
import { SearchPart } from "./server/SearchPart";
import { DictationNow } from "./voice/DictationNow";
import { Card, PanelSkeleton } from "./ui";

const ICONS: Record<string, Icon> = {
  google: IconBrandGoogle,
  microsoft: IconBrandWindows,
  dropbox: IconBrandDropbox,
  oidc: IconId,
  saml: IconBuilding,
  ldap: IconAddressBook,
  sign_in_tries: IconLock,
  server_terminal_code: IconClockCheck,
  robot_check: IconRobotOff,
  telegram: IconBrandTelegram,
  whatsapp: IconBrandWhatsapp,
  discord: IconBrandDiscord,
  slack: IconBrandSlack,
  mattermost: IconMessages,
  rocket_chat: IconRocket,
  zulip: IconBrandZulip,
  matrix: IconBrandMatrix,
  teams: IconBrandTeams,
  google_chat: IconBrandGoogle,
  messenger: IconBrandMessenger,
  line: IconBrandLine,
  viber: IconBrandViber,
  sms: IconDeviceMobileMessage,
  signal: IconBrandSignal,
  irc: IconHash,
  xmpp: IconAt,
  nextcloud_talk: IconBrandNextcloud,
  // Zalo and Feishu have no logo in the icon set; WeCom is WeChat's app for organizations.
  zalo: IconBubbleText,
  feishu: IconFeather,
  wecom: IconBrandWechat,
  dingtalk: IconBrandDingtalk,
  mobile_push: IconDeviceMobile,
  max_upload: IconFileUpload,
  storage_quota: IconDatabase,
  trash: IconTrash,
  usage_detail: IconChartBar,
  session: IconLogin2,
  device: IconDevices,
  api_rate: IconGauge,
  push_contact: IconBellRinging,
  private_mail: IconMail,
  private_calendars: IconCalendar,
  private_apis: IconApi,
  private_mcp: IconPlugConnected,
  private_vaults: IconVault,
  private_ssh: IconServer,
  app_registries: IconApps,
  video_sites: IconVideo,
  app_publishers: IconCertificate,
  trusted_proxies: IconRoute,
  update_channel: IconRefresh,
  auto_updates: IconClockCheck,
  install_count: IconUsersGroup,
  backups: IconDatabaseExport,
  model_retries: IconRepeat,
  model_failover: IconArrowsExchange,
  learning: IconSchool,
  topics: IconFolders,
  dictation: IconMicrophone,
  home_layout: IconLayoutDashboard,
  accent: IconPalette,
  request_limits: IconGauge,
  research: IconTelescope,
  compaction: IconFold,
  thinking: IconBulb,
  web_search: IconWorldSearch,
  papers: IconBooks,
  together: IconSchool,
  tuning_localai: IconServer,
  traces: IconTimeline,
};

/** Administration → Connected services, Single sign-on, Chat apps…: what used to be variables (ADR-0083). */
export const ServicesSettings = () => <OptionCard id="services" />;
export const SignOnSettings = () => <OptionCard id="signOn" />;
export const ChatAppsSettings = () => <OptionCard id="chatApps" />;
export const RetentionSettings = () => <OptionCard id="retention" />;
export const NetworkSettings = () => (
  <div className="flex flex-col gap-4">
    <OptionCard id="private" />
    <OptionCard id="proxies" />
    <OptionCard id="trusted" />
    <OptionCard id="videos" />
  </div>
);

/** Those of the code sandbox have their own form (`SandboxLimits`), and the features their own list. */
type CardId = Exclude<OptionCardId, "sandbox" | "features">;

interface OptionsOf {
  id: CardId;
  /** One of its settings alone, under its own name: a step of the setup assistant. */
  only?: string;
}

/** A card of settings of the instance, each with what it is now and who decided it. */
export function OptionCard({ id, only }: OptionsOf) {
  const t = useTranslations("options");
  const tt = useTranslations("settings.tabs");
  const titles: Record<CardId, { title: string; intro?: string }> = {
    services: { title: t("services.title"), intro: t("services.intro") },
    signOn: { title: t("signOn.title"), intro: t("signOn.intro") },
    signInProtection: { title: t("signInProtection.title"), intro: t("signInProtection.intro") },
    terminal: { title: t("terminal.title") },
    chatApps: { title: t("chatApps.title"), intro: t("chatApps.intro") },
    retention: { title: t("retention.title"), intro: t("retention.intro") },
    private: { title: t("network.private"), intro: t("network.intro") },
    proxies: { title: t("network.proxies") },
    trusted: { title: t("network.trusted") },
    videos: { title: t("units.video_sites.name") },
    updates: { title: t("updates.title") },
    installCount: { title: t("units.install_count.name") },
    backups: { title: t("units.backups.name") },
    home: { title: t("home.title"), intro: t("home.intro") },
    found: { title: t("units.people_found.name") },
    wake: { title: t("units.wake_phrase.name") },
    dictation: { title: t("units.dictation.name") },
    models: { title: t("models.title"), intro: t("models.intro") },
    requests: { title: t("requests.title"), intro: t("requests.intro", { tab: tt("limits") }) },
  };
  const said = only ? { title: t(`units.${only}.name`) } : titles[id];
  const rows = useOptionRows({ id, only }, said.title);
  return rows.state === "shown" ? (
    <Card id={`options-${only ?? id}`} {...said}>
      {rows.content}
    </Card>
  ) : (
    rows.content
  );
}

/** The same settings, inside the card of what they are about. */
export function OptionRows({ id, title }: OptionsOf & { title: string }) {
  return <>{useOptionRows({ id }, title).content}</>;
}

function useOptionRows(
  { id, only }: OptionsOf,
  title: string,
): { state: "failed" | "loading" | "none" | "shown"; content: ReactNode } {
  const t = useTranslations("options");
  const tc = useTranslations();
  const { data, error, refetch } = useInstanceSettings();
  const [editing, setEditing] = useState<string | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  if (error)
    return {
      state: "failed",
      content: (
        <div className="flex items-center gap-3 text-sm">
          {errorMessage(error, tc)}
          <Button size="xs" variant="default" onClick={() => refetch()}>
            {tc("common.retry")}
          </Button>
        </div>
      ),
    };
  const units = only ? [only] : OPTION_CARDS[id];
  if (!data) return { state: "loading", content: <PanelSkeleton rows={units.length} /> };

  const find = (unit: string) => {
    for (const g of data.groups) {
      const setting = g.settings.find((s) => s.id === unit);
      if (setting) return { setting, byHost: g.by_host };
    }
    return null;
  };
  const shown = units.flatMap((unit) => find(unit) ?? []);
  // A server older than the app, or a recording of the demo, may know none of them.
  if (shown.length === 0) return { state: "none", content: null };
  const byHost = shown.some((s) => s.byHost);
  const of = (unit: string | null) => (unit ? (find(unit)?.setting ?? null) : null);
  const content = (
    <>
      {byHost && (
        <Alert color="gray" variant="light">
          {t("byHost")}
        </Alert>
      )}
      <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={title}>
        {shown.map(({ setting }) => (
          <OptionRow
            key={setting.id}
            setting={setting}
            locked={byHost}
            onEdit={() => setEditing(setting.id)}
            onRemove={() => setRemoving(setting.id)}
          />
        ))}
      </ul>
      {!byHost && <p className="m-0 text-xs text-muted">{t("live")}</p>}
      <OptionForm setting={of(editing)} onClose={() => setEditing(null)} />
      <OptionRemoval setting={of(removing)} onClose={() => setRemoving(null)} />
    </>
  );
  return { state: "shown", content };
}

function OptionRow({
  setting: s,
  locked,
  onEdit,
  onRemove,
}: {
  setting: InstanceSetting;
  /** The hosting service decides: nothing to change here. */
  locked: boolean;
  onEdit: () => void;
  onRemove: () => void;
}) {
  const t = useTranslations("options");
  const ago = useRelativeTime();
  const UnitIcon = ICONS[s.id] ?? IconServer;
  const name = t(`units.${s.id}.name`);
  const service = isService(s);
  const fixed = locked || s.source === "environment";
  const [linking, setLinking] = useState(false);
  return (
    <li
      className="flex flex-wrap items-start gap-3 rounded-xl border border-line bg-surface px-3 py-2"
      data-testid={`option-${s.id}`}
    >
      <UnitIcon size={20} className="shrink-0 text-accent" aria-hidden="true" />
      <div className="min-w-0 flex-[1_1_240px]">
        <div className="flex flex-wrap items-center gap-2">
          <b className="text-[13px] font-medium">{name}</b>
          {s.source === "environment" && (
            <InfoBadge
              info={t("environmentInfo", { variables: s.variables.join(", ") })}
              size="sm"
              variant="light"
              color="gray"
            >
              {t("environment")}
            </InfoBadge>
          )}
        </div>
        <small className="block text-[11px] text-muted">
          {s.id === "oidc" || s.id === "saml"
            ? t(`units.${s.id}.about`, { provider: providerName(s) })
            : t(`units.${s.id}.about`)}
        </small>
        <Now setting={s} />
        {s.id === "web_search" && !locked && <SearchPart />}
        {s.source === "app" && s.updated_at && (
          <small className="block text-[11px] text-muted">{t("changed", { when: ago(s.updated_at) })}</small>
        )}
      </div>
      {s.id === "signal" && isOn(s) && !locked && (
        <>
          <Button size="xs" variant="default" onClick={() => setLinking(true)}>
            {t("signalLink.open")}
          </Button>
          <SignalLink setting={s} opened={linking} onClose={() => setLinking(false)} />
        </>
      )}
      {!fixed && (
        <div className="flex flex-wrap gap-2">
          <Button
            size="xs"
            variant={service && !isOn(s) ? "filled" : "default"}
            onClick={onEdit}
            aria-label={`${t(service && !isOn(s) ? "setUp" : "edit")}: ${name}`}
          >
            {t(service && !isOn(s) ? "setUp" : "edit")}
          </Button>
          {s.source === "app" && (
            <Button
              size="xs"
              variant="subtle"
              color={service ? "red" : undefined}
              onClick={onRemove}
              aria-label={`${t(service ? "remove" : "reset")}: ${name}`}
            >
              {t(service ? "remove" : "reset")}
            </Button>
          )}
        </div>
      )}
    </li>
  );
}

const providerName = (s: InstanceSetting) => s.fields.find((f) => f.name === "name")?.value ?? "";

/** What applies now. */
function Now({ setting: s }: { setting: InstanceSetting }) {
  const t = useTranslations("options");
  const tv = useTranslations("views");
  const hourOf = useHour();
  if (isService(s))
    return (
      <small className={`mt-1 block text-xs ${isOn(s) ? "text-ok" : "text-muted"}`}>
        {isOn(s) ? t("on") : t("off")}
      </small>
    );
  if (s.id === "dictation") return <DictationNow setting={s} />;
  // Several values (the limits of a request): each one with its name.
  if (s.fields.length > 1) {
    const said = s.fields
      .map((f) => {
        const value = f.value ?? f.default ?? "";
        const shown =
          f.kind === "choice"
            ? t(`units.${s.id}.${f.name}_${value}`)
            : f.kind === "toggle"
              ? tv(value === "true" ? "yes" : "no")
              : f.kind === "list"
                ? asLines(value).split("\n").filter(Boolean).join(", ")
                : isHour(s.id, f.name)
                  ? hourOf(Number(value))
                  : f.zero && value === "0"
                    ? t("unlimited")
                    : value;
        return t.has(`units.${s.id}.${f.name}`) && shown ? `${t(`units.${s.id}.${f.name}`)}: ${shown}` : null;
      })
      .filter(Boolean);
    return said.length > 0 ? (
      <small className="mt-1 block text-xs text-ink [overflow-wrap:anywhere]">{said.join(" · ")}</small>
    ) : null;
  }
  const field = s.fields[0];
  if (!field) return null;
  const value = field.value ?? "";
  if (s.id === "home_layout") return <NowLayout id={value} />;
  if (s.id === "instance_accent") return <NowAccent id={value} />;
  if (field.kind === "list") {
    const lines = asLines(value).split("\n").filter(Boolean);
    return lines.length === 0 ? (
      <small className="mt-1 block text-xs text-ink">{t("none")}</small>
    ) : (
      <ul className="m-0 mt-1 flex list-none flex-col p-0">
        {lines.map((line) => (
          <li key={line}>
            <code className="text-xs [overflow-wrap:anywhere]">{line}</code>
          </li>
        ))}
      </ul>
    );
  }
  const amount = AMOUNTS[s.id];
  const said =
    field.kind === "choice"
      ? t(`units.${s.id}.${field.name}_${value}`)
      : amount
        ? field.zero && value === "0"
          ? t("unlimited")
          : t(`amounts.${amount}`, { n: Number(value) })
        : value;
  return said ? <small className="mt-1 block text-xs text-ink [overflow-wrap:anywhere]">{said}</small> : null;
}

/** What it looks like, as in My Bragnan. */
function NowAccent({ id }: { id: string }) {
  const t = useTranslations("settings.accent.names");
  const theme = useComputedColorScheme("dark");
  const accent = accentOf(id);
  return (
    <div className="mt-2 flex items-center gap-2">
      <ColorSwatch color={accentOn(accent, theme)} size={18} withShadow={false} />
      <span className="text-[13px] font-medium">{t(accent.id)}</span>
    </div>
  );
}

function NowLayout({ id }: { id: string }) {
  const nameOf = useLayoutName();
  const layout = layoutOf(id, undefined);
  return (
    <div className="mt-2 flex items-center gap-3">
      <div className="w-24 shrink-0">
        <LayoutPicture layout={layout} phone={false} />
      </div>
      <span className="text-[13px] font-medium">{nameOf(layout)}</span>
    </div>
  );
}

/** For an administrator, beside a text saying that something is not set up: the screen where it is. */
export function OpenOption({
  section,
  allow,
}: {
  section: "services" | "chatApps" | "network" | "features";
  allow?: boolean;
}) {
  const t = useTranslations("options");
  const role = useMe().data?.role;
  const openSettings = useUi((s) => s.openSettings);
  if (!opens(role, section)) return null;
  return (
    <Button size="xs" variant="default" className="self-start" onClick={() => openSettings(section)}>
      {t(allow ? "goAllow" : "goSetUp")}
    </Button>
  );
}
