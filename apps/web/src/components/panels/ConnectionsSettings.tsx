"use client";

import { Button } from "@mantine/core";
import {
  IconApi,
  IconBrandDropbox,
  IconBrandGoogle,
  IconBrandWindows,
  IconPlugConnected,
  IconRefresh,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { confirmAction } from "@/components/Confirm";
import { Notice } from "@/components/Notice";
import {
  useCheckOAuthConnection,
  useDeleteOAuthConnection,
  useOAuthConnections,
  type OAuthConnection,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useRelativeTime } from "@/lib/time";
import { InfoBadge } from "../Explain";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

const providerIcon = {
  google: IconBrandGoogle,
  microsoft: IconBrandWindows,
  dropbox: IconBrandDropbox,
  mcp: IconPlugConnected,
  api: IconApi,
} as const;

/** Where to sign in again: what uses the connection says so. */
const help = (purpose: string) =>
  purpose === "mcp" || purpose === "api" || purpose === "drive" ? purpose : "mail";

/** My Bragnan → Connected accounts (C-005): sign-ins at other services that Bragnan keeps. */
export function ConnectionsSettings() {
  const t = useTranslations("oauth");
  const tc = useTranslations();
  const { data, isLoading, error, refetch } = useOAuthConnections();
  return (
    <Card id="oauth-connections" title={t("title")} intro={t("intro")}>
      {isLoading ? (
        <ListSkeleton rows={2} />
      ) : error ? (
        <div className="flex items-center gap-3 text-sm">
          {errorMessage(error, tc)}
          <Button size="xs" variant="default" onClick={() => refetch()}>
            {tc("common.retry")}
          </Button>
        </div>
      ) : !data?.length ? (
        <Empty>{t("empty")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {data.map((c) => (
            <ConnectionRow key={c.id} connection={c} />
          ))}
        </ul>
      )}
    </Card>
  );
}

function ConnectionRow({ connection: c }: { connection: OAuthConnection }) {
  const t = useTranslations("oauth");
  const ago = useRelativeTime();
  const notify = useNotify();
  const check = useCheckOAuthConnection();
  const remove = useDeleteOAuthConnection();
  const Icon = providerIcon[c.provider as keyof typeof providerIcon] ?? IconPlugConnected;
  const active = c.status === "active";
  const provider = t(
    `provider.${c.provider === "google" || c.provider === "microsoft" || c.provider === "dropbox" || c.provider === "api" ? c.provider : "mcp"}`,
  );
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <Icon size={20} className="mt-0.5 self-start text-accent" aria-hidden="true" />
      <div className="words">
        <div className="flex flex-wrap items-center gap-2">
          <b className="truncate text-[13px] font-medium">{c.account}</b>
          <InfoBadge
            info={t(
              `statusInfo.${["active", "needs_reconnect", "missing_scopes", "unreachable"].includes(c.status) ? c.status : "unreachable"}`,
            )}
            size="sm"
            variant="dot"
            color={active ? "teal" : c.status === "unreachable" ? "yellow" : "red"}
          >
            {t(
              `status.${["active", "needs_reconnect", "missing_scopes", "unreachable"].includes(c.status) ? c.status : "unreachable"}`,
            )}
          </InfoBadge>
        </div>
        <small className="block truncate text-[11px] text-muted">
          {provider}
          {c.used_by && ` · ${t("usedBy", { name: c.used_by })}`}
          {c.last_used_at && ` · ${t("lastUsed", { date: ago(c.last_used_at) })}`}
        </small>
        {c.scopes_granted.length > 0 && (
          <small className="block truncate text-[11px] text-muted" title={c.scopes_granted.join(" ")}>
            {t("scopes", { scopes: c.scopes_granted.join(", ") })}
          </small>
        )}
        {!active && <Notice className="mt-1.5">{t(`help.${help(c.purpose)}`)}</Notice>}
      </div>
      <div className="flex gap-2">
        <Button
          size="xs"
          variant="default"
          leftSection={<IconRefresh size={14} aria-hidden="true" />}
          loading={check.isPending}
          onClick={() =>
            check.mutate(c.id, {
              onSuccess: (r) =>
                r.status === "active"
                  ? notify.saved(t("checkOk"))
                  : notify.warn(t(`help.${help(r.purpose)}`)),
              onError: notify.error,
            })
          }
        >
          {t("check")}
        </Button>
        <Button
          size="xs"
          variant="subtle"
          color="red"
          loading={remove.isPending}
          onClick={async () => {
            const asked = {
              message: t("disconnectConfirm", { account: c.account }),
              confirmLabel: t("disconnect"),
            };
            if (!(await confirmAction(asked))) return;
            remove.mutate(c.id, {
              onSuccess: (r) =>
                r.revoked ? notify.saved(t("disconnected")) : notify.warn(t("notRevoked", { provider })),
              onError: notify.error,
            });
          }}
        >
          {t("disconnect")}
        </Button>
      </div>
    </li>
  );
}
