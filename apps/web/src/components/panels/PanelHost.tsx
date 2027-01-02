"use client";

import { ActionIcon, Tooltip } from "@mantine/core";
import { IconArrowLeft, IconTools } from "@tabler/icons-react";
import dynamic from "next/dynamic";
import { useTranslations } from "next-intl";
import { useGuide } from "@/lib/guide";
import { placeOf } from "@/lib/menu";
import { usePanelPlace, useScrollMemoryAround } from "@/lib/scrollMemory";
import { routeOf } from "@/lib/routes";
import { usePhone } from "@/lib/screen";
import { usePanelRoute, useUi, type PanelId } from "@/lib/store";
import { InfoBadge } from "../Explain";
import { useFormOpen } from "../FormModal";
import { LargeWindow } from "../LargeWindow";
import { RoleNotice } from "../RoleNotice";
import { EVERYDAY } from "./everyday";
import { Loaded } from "./NotLoaded";
import { SectionTitle } from "./SectionsList";
import { WithoutConnection } from "./WithoutConnection";

// Heavy modules are loaded only when their panel opens.
const MemoryPanel = dynamic(() => import("./MemoryPanel"));
const TasksPanel = dynamic(EVERYDAY.tasks);
const TablesPanel = dynamic(() => import("./TablesPanel"));
const CalendarPanel = dynamic(EVERYDAY.calendar);
const AutomationsPanel = dynamic(EVERYDAY.automations);
const FilesPanel = dynamic(EVERYDAY.files);
const ActivityPanel = dynamic(() => import("./ActivityPanel"));
const VaultPanel = dynamic(() => import("./VaultPanel"));
const AccountPanel = dynamic(() => import("./AccountPanel"));
const AdminPanel = dynamic(() => import("./AdminPanel"));
const HealthPanel = dynamic(() => import("./HealthPanel"));
const HomePanel = dynamic(() => import("./HomePanel"));
const StatsPanel = dynamic(() => import("./StatsPanel"));
const AppsPanel = dynamic(() => import("./AppsPanel"));
const RequestsPanel = dynamic(EVERYDAY.requests);
const SpacesPanel = dynamic(() => import("./SpacesPanel"));
const SkillsPanel = dynamic(() => import("./SkillsPanel"));

const implemented: Partial<Record<PanelId, React.ComponentType>> = {
  memory: MemoryPanel,
  tasks: TasksPanel,
  tables: TablesPanel,
  calendar: CalendarPanel,
  automations: AutomationsPanel,
  files: FilesPanel,
  activity: ActivityPanel,
  vault: VaultPanel,
  account: AccountPanel,
  admin: AdminPanel,
  health: HealthPanel,
  home: HomePanel,
  stats: StatsPanel,
  apps: AppsPanel,
  skills: SkillsPanel,
  requests: RequestsPanel,
  spaces: SpacesPanel,
};

export function PanelHost() {
  const t = useTranslations();
  const open = useUi((s) => s.panel !== null);
  const panel = useUi((s) => s.panel ?? s.shown?.panel);
  const close = useUi((s) => s.closePanel);
  const formOpen = useFormOpen();
  // The guide shows places inside panels: the keyboard is its own meanwhile.
  const guided = useGuide((s) => s.steps.length > 0);
  const Body = panel ? implemented[panel] : undefined;
  const item = placeOf(panel);
  const Icon = item?.icon;
  const phone = usePhone();
  const from = useUi((s) => !!s.trail && !!routeOf(s.trail.from)?.panel);
  const { section, list: atList } = usePanelRoute(panel === "admin" ? "admin" : "account");

  return (
    <LargeWindow
      opened={open}
      onClose={close}
      closeOnEscape={!formOpen && !guided}
      trapFocus={!guided}
      title={
        (panel === "account" || panel === "admin") && phone && !atList ? (
          <SectionTitle panel={panel} section={section} back={from && <Back />} />
        ) : (
          panel && (
            <div className="flex items-center gap-3">
              <Back />
              {Icon && (
                <span className="grid h-[43px] w-[43px] place-items-center rounded-[15px] border border-line bg-surface text-accent">
                  <Icon size={20} stroke={1.55} aria-hidden="true" />
                </span>
              )}
              <span className="flex flex-col gap-1.5">
                <span className="flex items-center gap-2.5 text-[19px] font-semibold leading-tight tracking-[-0.4px]">
                  <span data-name>{t(`menu.items.${panel}.label`)}</span>
                  {(panel === "account" || panel === "admin") && (
                    <InfoBadge variant="light" size="sm" info={t(`settings.scope.${panel}.info`)}>
                      {t(`settings.scope.${panel}.label`)}
                    </InfoBadge>
                  )}
                </span>
                <span className="block text-xs leading-snug text-muted">
                  {t(`menu.items.${panel}.description`)}
                </span>
              </span>
            </div>
          )
        )
      }
    >
      {/* These two keep the place of their content themselves: their sections scroll apart. */}
      {panel && panel !== "account" && panel !== "admin" && <PanelScroll panel={panel} resume={!guided} />}
      <RoleNotice capability={item?.uses} />
      {Body ? (
        <Loaded key={panel}>
          {panel && <WithoutConnection panel={panel} />}
          <Body />
        </Loaded>
      ) : (
        <Unavailable />
      )}
    </LargeWindow>
  );
}

/** Back to the screen this one was opened from, when a button of that screen led here. */
function Back() {
  const t = useTranslations();
  const from = useUi((s) => s.trail?.from);
  const goBack = useUi((s) => s.goBack);
  const panel = from ? routeOf(from)?.panel : null;
  if (!panel) return null;
  const label = t("panel.backTo", { screen: t(`menu.items.${panel}.label`) });
  return (
    <Tooltip label={label}>
      <ActionIcon variant="subtle" color="gray" size="lg" aria-label={label} onClick={goBack}>
        <IconArrowLeft size={20} stroke={1.7} aria-hidden="true" />
      </ActionIcon>
    </Tooltip>
  );
}

/** Keeps the scroll of each page of the panel (lib/scrollMemory.ts). */
function PanelScroll({ panel, resume }: { panel: PanelId; resume: boolean }) {
  return <span hidden ref={useScrollMemoryAround(usePanelPlace(panel), resume)} />;
}

function Unavailable() {
  const t = useTranslations("panel");
  return (
    <div className="flex flex-col items-center gap-3 px-6 py-12 text-center">
      <IconTools size={40} stroke={1.3} className="text-accent" aria-hidden="true" />
      <h3 className="text-base font-semibold">{t("unavailableTitle")}</h3>
      <p className="max-w-md text-sm text-muted">{t("unavailableBody")}</p>
    </div>
  );
}
