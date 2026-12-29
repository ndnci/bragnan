"use client";

import { Button, SegmentedControl, Switch, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  type Icon,
  IconAddressBook,
  IconBuildingBank,
  IconApi,
  IconArrowsExchange,
  IconAppWindow,
  IconBrackets,
  IconChecklist,
  IconCodeCircle,
  IconColumns3,
  IconDeviceMobileQuestion,
  IconDeviceWatch,
  IconBulb,
  IconMessage2Bolt,
  IconEar,
  IconEyeCheck,
  IconFileTypePpt,
  IconFolderHeart,
  IconHammer,
  IconHeartbeat,
  IconLink,
  IconListCheck,
  IconPlayerPlay,
  IconMicrophone,
  IconLanguage,
  IconPhone,
  IconPhoneOutgoing,
  IconScreenShare,
  IconNotes,
  IconPackage,
  IconPencil,
  IconPointer,
  IconTerminal2,
  IconPresentation,
  IconRobot,
  IconScan,
  IconSearch,
  IconServerBolt,
  IconSettingsAutomation,
  IconShieldCheck,
  IconShieldHalf,
  IconSunrise,
  IconTable,
  IconWorldUpload,
  IconTargetArrow,
  IconTimeline,
  IconToggleRight,
  IconTool,
  IconWand,
  IconWorld,
  IconWorldSearch,
  IconUsersGroup,
  IconVideo,
  IconWorldWww,
  IconZoomExclamation,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useId, useState } from "react";
import { type InstanceFeature, useInstanceFeatures, useSetInstanceFeature } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { FEATURE_GROUPS, type FeatureFilter, shownFeatures, useFeatureWords } from "@/lib/features";
import { useUi } from "@/lib/store";
import { Command } from "../Copy";
import { GuideLink, InfoBadge } from "../Explain";
import { Card, Empty, PanelSkeleton, useNotify } from "./ui";

const ICONS: Record<string, Icon> = {
  web_search: IconWorldSearch,
  traces: IconTimeline,
  internet: IconWorldWww,
  browser: IconWorld,
  workshop: IconTool,
  app_builds: IconHammer,
  voice: IconMicrophone,
  thinking: IconBulb,
  thoughts: IconMessage2Bolt,
  self_check: IconListCheck,
  requests_together: IconArrowsExchange,
  wake_phrase: IconEar,
  openai_api: IconApi,
  scim: IconUsersGroup,
  answer_links: IconLink,
  public_apps: IconWorldUpload,
  group_spaces: IconUsersGroup,
  morning_brief: IconSunrise,
  read_scans: IconScan,
  kept_folders: IconFolderHeart,
  memory_tidy: IconWand,
  contacts: IconAddressBook,
  bank_accounts: IconBuildingBank,
  health_data: IconHeartbeat,
  edit_messages: IconPencil,
  compare_models: IconColumns3,
  office_files: IconFileTypePpt,
  outside_media: IconPlayerPlay,
  link_previews: IconLink,
  import_assistant: IconServerBolt,
  tables: IconTable,
  tasks_alone: IconChecklist,
  automation_care: IconSettingsAutomation,
  goals: IconTargetArrow,
  linked_notes: IconBrackets,
  write_together: IconUsersGroup,
  packs: IconPackage,
  demonstrations: IconPresentation,
  mcp_screens: IconAppWindow,
  interpreter: IconLanguage,
  live_talk: IconPhone,
  talk_sight: IconScreenShare,
  phone_calls: IconPhoneOutgoing,
  join_calls: IconVideo,
  recordings: IconNotes,
  your_browser: IconPointer,
  coding_agents: IconTerminal2,
  outside_agents: IconRobot,
  your_phone: IconDeviceMobileQuestion,
  phone_widgets: IconDeviceWatch,
  security_check: IconShieldCheck,
  second_opinion: IconEyeCheck,
  own_checks: IconCodeCircle,
  traps: IconShieldHalf,
  trap_reader: IconZoomExclamation,
};

/** The model other programs name: Bragnan chooses the real one, as for any request. */
const MODEL = "bragnan";

/** Administration → Features (ADR-0157): everything that is on or off for everyone, in one list. */
export function FeaturesSettings() {
  const t = useTranslations("features");
  const tAll = useTranslations();
  const features = useInstanceFeatures();
  const words = useFeatureWords();
  const [typed, setTyped] = useState("");
  const [filter, setFilter] = useState<FeatureFilter>("all");

  if (features.isPending) return <PanelSkeleton />;
  if (features.isError) return <Alert color="red">{errorMessage(features.error, tAll)}</Alert>;
  const shown = shownFeatures(features.data, words, typed, filter);
  return (
    <div className="flex flex-col gap-4">
      <Card id="features" title={t("title")} intro={t("intro")}>
        <div className="flex flex-wrap items-center gap-3">
          <TextInput
            className="min-w-0 flex-[1_1_220px]"
            type="search"
            aria-label={t("search")}
            placeholder={t("search")}
            leftSection={<IconSearch size={16} aria-hidden="true" />}
            value={typed}
            onChange={(e) => setTyped(e.currentTarget.value)}
          />
          <SegmentedControl
            aria-label={t("filter")}
            value={filter}
            onChange={(v) => setFilter(v as FeatureFilter)}
            data={(["all", "on", "off"] as const).map((value) => ({ value, label: t(value) }))}
          />
        </div>
      </Card>
      {shown.length === 0 && <Empty>{t("none")}</Empty>}
      {FEATURE_GROUPS.map((group) => {
        const here = shown.filter((f) => f.group === group);
        if (here.length === 0) return null;
        return (
          <section key={group} className="flex flex-col gap-2" aria-labelledby={`features-${group}`}>
            <h3 id={`features-${group}`} className="m-0 px-1 text-xs font-semibold text-muted">
              {t(`groups.${group}`)}
            </h3>
            <ul
              className="m-0 grid list-none grid-cols-1 gap-3 p-0 lg:grid-cols-2"
              aria-labelledby={`features-${group}`}
            >
              {here.map((f) => (
                <Feature key={f.id} feature={f} {...words(f.id)} />
              ))}
            </ul>
          </section>
        );
      })}
    </div>
  );
}

function Feature({ feature: f, name, about }: { feature: InstanceFeature; name: string; about: string }) {
  const t = useTranslations("features");
  const set = useSetInstanceFeature();
  const openSettings = useUi((s) => s.openSettings);
  // Another screen would open behind the setup assistant.
  const onboarding = useUi((s) => s.onboardingOpen);
  const notify = useNotify();
  const id = useId();
  const FeatureIcon = ICONS[f.id] ?? IconToggleRight;
  const why = f.fixed ? t(`fixed.${f.fixed}`) : null;
  const elsewhere = f.section !== "features" && !onboarding;
  const address = f.id === "openai_api" && f.on;
  const change = (on: boolean) =>
    set.mutate(
      { id: f.id, on },
      {
        onError: notify.error,
        onSuccess: () => notify.saved(t(on ? "turnedOn" : "turnedOff", { name })),
      },
    );
  return (
    <li
      // The address stays on one line.
      className={`flex flex-col gap-3 rounded-2xl border border-line bg-bg p-4 ${address ? "lg:col-span-2" : ""}`}
      data-feature={f.id}
      aria-labelledby={`${id}-name`}
    >
      <div className="flex items-start gap-3">
        <FeatureIcon size={24} stroke={1.6} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <div className="flex flex-wrap items-start justify-between gap-2">
            <h4 id={`${id}-name`} className="m-0 min-w-0 flex-[1_1_140px] text-sm font-semibold">
              {name}
            </h4>
            <span className="flex flex-wrap gap-1">
              {f.experimental && (
                <InfoBadge info={t("experimentalInfo")} size="sm" variant="light" color="accent">
                  {t("experimental")}
                </InfoBadge>
              )}
              {f.sensitive && (
                <InfoBadge info={t("sensitiveInfo")} size="sm" variant="light" color="yellow">
                  {t("sensitive")}
                </InfoBadge>
              )}
            </span>
          </div>
          <p id={`${id}-about`} className="m-0 text-xs text-muted">
            {about}
          </p>
        </div>
      </div>
      {address && <OpenAiAddress />}
      <div className="mt-auto flex flex-wrap items-center justify-between gap-3">
        <div className="flex min-w-0 flex-[1_1_160px] flex-col gap-1">
          <Switch
            checked={f.on}
            label={t(f.on ? "on" : "off")}
            aria-label={name}
            aria-describedby={why ? `${id}-about ${id}-why` : `${id}-about`}
            data-reason-shown
            disabled={why !== null || set.isPending}
            onChange={(e) => change(e.currentTarget.checked)}
          />
          {why && (
            <small id={`${id}-why`} className="text-[11px] text-muted">
              {why}
            </small>
          )}
        </div>
        {elsewhere && (
          <Button
            size="xs"
            variant="default"
            aria-label={`${t(f.on ? "details" : "setUp")}: ${name}`}
            onClick={() => openSettings(f.section)}
          >
            {t(f.on ? "details" : "setUp")}
          </Button>
        )}
      </div>
    </li>
  );
}

/** What a program is given to talk to Bragnan as it does to a model. */
function OpenAiAddress() {
  const t = useTranslations("features.openai_api");
  const openSettings = useUi((s) => s.openSettings);
  const onboarding = useUi((s) => s.onboardingOpen);
  return (
    <div className="flex flex-col items-start gap-2 rounded-xl bg-surface p-3 text-xs">
      <span>{t("how", { model: MODEL })}</span>
      <Command>{`${window.location.origin}/api/v1/openai`}</Command>
      <div className="flex flex-wrap items-center gap-3">
        {!onboarding && (
          <Button size="compact-sm" variant="light" onClick={() => openSettings("sessions")}>
            {t("token")}
          </Button>
        )}
        <GuideLink page="docs/operations/openai-address" />
      </div>
    </div>
  );
}
