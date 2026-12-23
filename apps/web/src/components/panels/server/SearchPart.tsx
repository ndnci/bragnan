"use client";

import { Button } from "@mantine/core";
import { IconDownload, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { DisabledReason, InfoBadge } from "@/components/Explain";
import { usePlatform, useServer, type ServerAction } from "@/lib/api";
import { Command } from "../../Copy";
import { ServerActionModal } from "./ServerActionModal";

/**
 * SearXNG on this server, beside the choice of the search service (ADR-0099): whether it is there and answers,
 * and the way to install or uninstall it here, or the command where the manager is not installed. Nothing for a
 * role that does not see the server, nor on a platform whose template does not have it.
 */
export function SearchPart() {
  const t = useTranslations("server");
  const server = useServer();
  const platform = usePlatform();
  const [action, setAction] = useState<ServerAction | null>(null);
  if (!server.data || !platform.data || (!server.data.manager && platform.data.platform)) return null;
  const { manager, status } = server.data;
  const part = status?.components.find((c) => c.component === "search");
  if (!manager || !status || !part)
    return (
      <div className="mt-2 flex flex-col gap-1.5 text-xs text-muted">
        {t(manager ? "manager.silent" : "parts.search.byHand")}
        <Command>{manager ? "./install.sh status" : "./install.sh component add search"}</Command>
      </div>
    );
  const busy = status.job?.state === "running";
  return (
    <div className="mt-2 flex flex-wrap items-center gap-2" data-testid="search-part">
      <span className="text-xs">{t("parts.search.here")}</span>
      <InfoBadge
        size="sm"
        variant="light"
        color={!part.installed ? "gray" : part.running ? "green" : "yellow"}
        info={
          part.installed
            ? t(part.running ? "parts.runningInfo" : "parts.stoppedInfo")
            : t("parts.search.what")
        }
      >
        {part.installed ? t(part.running ? "parts.running" : "parts.stopped") : t("parts.absent")}
      </InfoBadge>
      <DisabledReason reason={busy ? t("manager.busy") : null}>
        <Button
          size="compact-xs"
          variant={part.installed ? "subtle" : "light"}
          color={part.installed ? "red" : undefined}
          leftSection={
            part.installed ? (
              <IconTrash size={13} aria-hidden="true" />
            ) : (
              <IconDownload size={13} aria-hidden="true" />
            )
          }
          aria-label={`${t(part.installed ? "parts.remove" : "parts.install")}: ${t("parts.search.name")}`}
          disabled={busy}
          onClick={() => setAction({ kind: part.installed ? "uninstall" : "install", component: "search" })}
        >
          {t(part.installed ? "parts.remove" : "parts.install")}
        </Button>
      </DisabledReason>
      <ServerActionModal action={action} onChange={setAction} onClose={() => setAction(null)} />
    </div>
  );
}
