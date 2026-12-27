"use client";

import { notifications } from "@mantine/notifications";
import { IconServer2 } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useSetHalted, useTools } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { KillSwitch } from "./PermissionsSettings";
import { OptionCard } from "./OptionsSettings";
import { SharedChecks } from "./OwnChecks";
import { SandboxMachines } from "./SandboxMachines";
import { SandboxSettings } from "./SandboxSettings";
import { PanelSkeleton } from "./ui";

/** Administration → Instance: what applies to everyone here. */
export function InstanceSettings() {
  const t = useTranslations("settings.permissions");
  const tc = useTranslations();
  const tools = useTools();
  const haltInstance = useSetHalted("instance");
  if (!tools.data) return <PanelSkeleton />;
  return (
    <div className="flex flex-col gap-4">
      <KillSwitch
        icon={<IconServer2 size={22} aria-hidden="true" />}
        title={t("instanceTitle")}
        help={t("instanceHelp")}
        on={tools.data.instance_halted}
        busy={haltInstance.isPending}
        onLabel={t("instancePaused")}
        offLabel={t("active")}
        onChange={(v) =>
          haltInstance.mutate(v, {
            onError: (e) =>
              notifications.show({
                message: errorMessage(e, tc),
                color: "red",
                closeButtonProps: { "aria-label": tc("common.close") },
              }),
          })
        }
        notice={null}
      />
      <OptionCard id="home" />
      <SharedChecks />
      <SandboxSettings />
      <SandboxMachines />
    </div>
  );
}
