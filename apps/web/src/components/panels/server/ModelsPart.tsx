"use client";

import { Button } from "@mantine/core";
import { IconDownload, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { DisabledReason } from "@/components/Explain";
import { usePlatform, useServer, useSetPlatformServices, type ServerAction } from "@/lib/api";
import { useSure } from "@/lib/useSure";
import { Command } from "../../Copy";
import { useNotify } from "../ui";
import { SeeJob } from "./RunningJob";
import { ServerActionModal } from "./ServerActionModal";

/**
 * Installs or uninstalls the part that runs models (ADR-0087), the way this instance can: through
 * the manager, through the platform it runs on, or with the command to run by hand.
 */
export function ModelsPart({ installed }: { installed: boolean }) {
  const t = useTranslations("server");
  const tl = useTranslations("settings.localModels");
  const tu = useTranslations("updates.platform");
  const sure = useSure();
  const server = useServer();
  const platform = usePlatform();
  const setServices = useSetPlatformServices();
  const notify = useNotify();
  const [action, setAction] = useState<ServerAction | null>(null);
  if (!server.data || !platform.data) return null;

  const managed = Boolean(server.data.manager && server.data.status);
  const p = platform.data;
  const onPlatform = !server.data.manager && Boolean(p.platform);
  if (!managed && !onPlatform)
    return (
      <div className="flex flex-col gap-1.5 text-xs text-muted">
        {server.data.manager ? t("manager.silent") : tl(installed ? "uninstallByHand" : "installByHand")}
        <Command>
          {server.data.manager
            ? "./install.sh status"
            : `./install.sh component ${installed ? "remove" : "add"} models`}
        </Command>
      </div>
    );

  const changing = p.change?.state === "running";
  const busy = managed ? server.data.status?.job?.state === "running" : changing;
  const running = managed && busy;
  const blocked = onPlatform
    ? (p.services_blocked ?? (!p.offers_models ? "old_template" : p.connection ? null : "not_connected"))
    : null;
  const reason = blocked ? t(`parts.blocked.${blocked}`) : busy ? t("manager.busy") : null;
  const ask = () => {
    if (onPlatform)
      void sure(installed ? "modelsPartOff" : "modelsPartOn", { platform: tu(`names.${p.platform}`) }, () =>
        setServices.mutate({ ...p.services, models: !installed }, { onError: notify.error }),
      );
    else if (installed) setAction({ kind: "uninstall", component: "models", delete_models: false });
    else setAction({ kind: "install", component: "models" });
  };
  return (
    <>
      {managed && <SeeJob size={installed ? "xs" : undefined} />}
      {!running && (
        <DisabledReason reason={reason}>
          {installed ? (
            <Button
              size="xs"
              variant="default"
              color="red"
              leftSection={<IconTrash size={14} aria-hidden="true" />}
              disabled={Boolean(reason)}
              loading={setServices.isPending}
              onClick={ask}
            >
              {tl("uninstall")}
            </Button>
          ) : (
            <Button
              leftSection={<IconDownload size={16} aria-hidden="true" />}
              disabled={Boolean(reason)}
              loading={setServices.isPending}
              onClick={ask}
            >
              {tl("install")}
            </Button>
          )}
        </DisabledReason>
      )}
      <ServerActionModal action={action} onChange={setAction} onClose={() => setAction(null)} />
    </>
  );
}
