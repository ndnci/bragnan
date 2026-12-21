"use client";

import { Button, CopyButton, Switch } from "@mantine/core";
import { IconExternalLink, IconLink, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { InfoBadge } from "@/components/Explain";
import { opens } from "@/lib/access";
import {
  useChatApps,
  useChats,
  useCreateChatCode,
  useDeleteChatLink,
  useMe,
  useUpdateChatLink,
  type ChatApp,
  type ChatCode,
  type ChatLink,
} from "@/lib/api";
import { CHAT_ICONS, linkText, OTHER_CHAT_ICON, split } from "@/lib/chatApps";
import { useRelativeTime } from "@/lib/time";
import { OpenOption } from "./OptionsSettings";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

/** My Bragnan → Chats (C-002, ADR-0101): talk to the assistant from the chat apps of this server. */
export function ChatsSettings() {
  const t = useTranslations("chats");
  const format = useFormatter();
  const role = useMe().data?.role;
  const apps = useChatApps();
  const chats = useChats();
  const { linkable, others } = split(apps.data ?? []);
  const names = (list: ChatApp[], type: "conjunction" | "disjunction") =>
    format.list(
      list.map((a) => a.title),
      { type },
    );

  return (
    <Card id="chats" title={t("title")} intro={t("intro")}>
      {!apps.data || !chats.data ? (
        <ListSkeleton rows={2} />
      ) : linkable.length === 0 ? (
        <>
          <Empty>{t("none", { apps: names(others, "disjunction") })}</Empty>
          <OpenOption section="chatApps" />
        </>
      ) : (
        <>
          <ul className="m-0 flex list-none flex-col gap-3 p-0">
            {linkable.map((app) => (
              <ChannelRow key={app.id} app={app} link={chats.data.links.find((l) => l.channel === app.id)} />
            ))}
          </ul>
          {others.length > 0 && opens(role, "chatApps") && (
            <div className="flex flex-col gap-2">
              <p className="m-0 text-xs text-muted">{t("others", { apps: names(others, "conjunction") })}</p>
              <OpenOption section="chatApps" />
            </div>
          )}
        </>
      )}
    </Card>
  );
}

function ChannelRow({ app, link }: { app: ChatApp; link?: ChatLink }) {
  const t = useTranslations("chats");
  const format = useFormatter();
  const ago = useRelativeTime();
  const notify = useNotify();
  const create = useCreateChatCode();
  const update = useUpdateChatLink();
  const remove = useDeleteChatLink();
  const [code, setCode] = useState<ChatCode | null>(null);
  useChats(!!code && !link);
  const Icon = CHAT_ICONS[app.id] ?? OTHER_CHAT_ICON;
  const name = app.title;

  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex flex-wrap items-center gap-3">
        <Icon size={20} className="text-accent" aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <span className="flex flex-wrap items-center gap-2">
            <b className="text-[13px] font-medium">{name}</b>
            {!app.confirmed && (
              <InfoBadge
                info={t("notConfirmedHint", { channel: name })}
                size="xs"
                variant="light"
                color="yellow"
              >
                {t("notConfirmed")}
              </InfoBadge>
            )}
          </span>
          <small className="block text-[11px] text-muted">
            {link
              ? t("linked", {
                  name: link.display_name || name,
                  date: ago(link.created_at),
                })
              : t("notLinked")}
          </small>
        </div>
        {link ? (
          <Button
            size="compact-sm"
            variant="subtle"
            color="red"
            leftSection={<IconTrash size={14} aria-hidden="true" />}
            loading={remove.isPending}
            onClick={async () => {
              if (
                !(await confirmAction({
                  message: t("removeConfirm", { channel: name }),
                  confirmLabel: t("remove"),
                }))
              )
                return;
              remove.mutate(link.id, { onSuccess: () => notify.saved(t("removed")), onError: notify.error });
            }}
          >
            {t("remove")}
          </Button>
        ) : (
          <Button
            size="compact-sm"
            leftSection={<IconLink size={14} aria-hidden="true" />}
            loading={create.isPending}
            onClick={() => create.mutate(app.id, { onSuccess: setCode, onError: notify.error })}
          >
            {code ? t("newCode") : t("link")}
          </Button>
        )}
      </div>

      {link && (
        <Switch
          color="accent"
          label={t("approvals")}
          description={t("approvalsHint")}
          checked={link.approvals}
          disabled={update.isPending}
          onChange={(e) =>
            update.mutate({ id: link.id, approvals: e.currentTarget.checked }, { onError: notify.error })
          }
        />
      )}
      {link && (
        <p className="m-0 text-xs text-muted">
          {app.window_hours != null && `${t("window", { channel: name, hours: app.window_hours })} `}
          {t("stopHint", { stop: app.stop })}
        </p>
      )}

      {!link && code && (
        <div
          className="flex flex-col gap-2 rounded-lg border border-dashed border-line p-3"
          aria-live="polite"
        >
          <div className="flex flex-wrap items-center gap-3">
            <code className="text-lg font-semibold tracking-[0.2em]" aria-label={t("codeLabel")}>
              {code.code}
            </code>
            <CopyButton value={code.code}>
              {({ copied, copy }) => (
                <Button size="compact-xs" variant="default" onClick={copy}>
                  {copied ? t("copied") : t("copy")}
                </Button>
              )}
            </CopyButton>
          </div>
          {/* Steps without list items: the row itself is one. */}
          <div className="flex flex-col gap-1 text-xs">
            <p className="m-0 flex gap-2">
              <span className="font-semibold text-accent" aria-hidden="true">
                1
              </span>
              <span>
                {app.address
                  ? t("sendTo", { text: linkText(app, code.code), address: app.address, channel: name })
                  : t("sendToServer", { text: linkText(app, code.code), channel: name })}{" "}
                {t("expires", { time: format.dateTime(new Date(code.expires_at), { timeStyle: "short" }) })}
              </span>
            </p>
            <p className="m-0 flex gap-2">
              <span className="font-semibold text-accent" aria-hidden="true">
                2
              </span>
              <span>{t("thenWrite", { channel: name })}</span>
            </p>
          </div>
          {code.url && (
            <div>
              <Button
                component="a"
                href={code.url}
                target="_blank"
                rel="noopener noreferrer"
                size="compact-sm"
                variant="default"
                rightSection={<IconExternalLink size={14} aria-hidden="true" />}
              >
                {t("open", { channel: name })}
              </Button>
            </div>
          )}
        </div>
      )}
    </li>
  );
}
