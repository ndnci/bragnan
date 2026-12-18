"use client";

import { Modal } from "@mantine/core";
import { IconServerCog, IconTools, IconUserCircle } from "@tabler/icons-react";
import dynamic from "next/dynamic";
import { useTranslations } from "next-intl";
import { menuItems } from "@/lib/menu";
import { useUi, type PanelId } from "@/lib/store";
import { useFormOpen } from "../FormModal";

// Heavy modules are loaded only when their panel opens.
const SettingsPanel = dynamic(() => import("./SettingsPanel"));
const MemoryPanel = dynamic(() => import("./MemoryPanel"));
const TasksPanel = dynamic(() => import("./TasksPanel"));
const AutomationsPanel = dynamic(() => import("./AutomationsPanel"));
const FilesPanel = dynamic(() => import("./FilesPanel"));
const ActivityPanel = dynamic(() => import("./ActivityPanel"));
const VaultPanel = dynamic(() => import("./VaultPanel"));
const AccountPanel = dynamic(() => import("./AccountPanel"));
const AdminPanel = dynamic(() => import("./AdminPanel"));
const HealthPanel = dynamic(() => import("./HealthPanel"));
const StatsPanel = dynamic(() => import("./StatsPanel"));
const AppsPanel = dynamic(() => import("./AppsPanel"));
const SkillsPanel = dynamic(() => import("./SkillsPanel"));

const implemented: Partial<Record<PanelId, React.ComponentType>> = {
  settings: SettingsPanel,
  memory: MemoryPanel,
  tasks: TasksPanel,
  automations: AutomationsPanel,
  files: FilesPanel,
  activity: ActivityPanel,
  vault: VaultPanel,
  account: AccountPanel,
  admin: AdminPanel,
  health: HealthPanel,
  stats: StatsPanel,
  apps: AppsPanel,
  skills: SkillsPanel,
};

// Panels opened from the account menu rather than the orbital menu.
const extraIcons: Partial<Record<PanelId, typeof IconUserCircle>> = {
  account: IconUserCircle,
  admin: IconServerCog,
};

export function PanelHost() {
  const t = useTranslations();
  const open = useUi((s) => s.panel !== null);
  const panel = useUi((s) => s.panel ?? s.lastPanel);
  const close = useUi((s) => s.closePanel);
  const formOpen = useFormOpen();
  const item = menuItems.find((m) => m.id === panel);
  const Body = panel ? implemented[panel] : undefined;
  const Icon = item?.icon ?? (panel ? extraIcons[panel] : undefined);

  return (
    <Modal
      opened={open}
      onClose={close}
      closeOnEscape={!formOpen}
      size={980}
      className="panel-modal"
      centered
      closeButtonProps={{ "aria-label": t("common.close") }}
      title={
        panel && (
          <div className="flex items-center gap-3">
            {Icon && (
              <span className="grid h-[43px] w-[43px] place-items-center rounded-[15px] border border-line bg-surface text-accent">
                <Icon size={20} stroke={1.55} aria-hidden="true" />
              </span>
            )}
            <span className="flex flex-col gap-1.5">
              <span className="block text-[19px] font-semibold leading-tight tracking-[-0.4px]">
                {t(`menu.items.${panel}.label`)}
              </span>
              <span className="block text-xs leading-snug text-muted">
                {t(`menu.items.${panel}.description`)}
              </span>
            </span>
          </div>
        )
      }
    >
      {Body ? <Body /> : <Unavailable />}
    </Modal>
  );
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
