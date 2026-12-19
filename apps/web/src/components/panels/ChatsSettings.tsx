"use client";

import { Button, CopyButton, Switch } from "@mantine/core";
import {
  IconBrandTelegram,
  IconBrandWhatsapp,
  IconExternalLink,
  IconLink,
  IconTrash,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import {
  useChats,
  useCreateChatCode,
  useDeleteChatLink,
  useUpdateChatLink,
  type ChatCode,
  type ChatLink,
  type Chats,
} from "@/lib/api";
import { useRelativeTime } from "@/lib/time";
import { OpenOption } from "./OptionsSettings";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

type Channel = "telegram" | "whatsapp";

const ICONS = { telegram: IconBrandTelegram, whatsapp: IconBrandWhatsapp } as const;

/** My Bragnan → Chats (C-002): talk to the assistant from Telegram or WhatsApp. */
export function ChatsSettings() {
  const t = useTranslations("chats");
  const chats = useChats();
  const available = (["telegram", "whatsapp"] as const).filter((c) => chats.data?.[c]);

  return (
    <Card id="chats" title={t("title")} intro={t("intro")}>
      {!chats.data ? (
        <ListSkeleton rows={2} />
      ) : available.length === 0 ? (
        <>
          <Empty>{t("none")}</Empty>
          <OpenOption section="chatApps" />
        </>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-3 p-0">
          {available.map((c) => (
            <ChannelRow
              key={c}
              channel={c}
              chats={chats.data}
              link={chats.data.links.find((l) => l.channel === c)}
            />
          ))}
        </ul>
      )}
    </Card>
  );
}

function ChannelRow({ channel, chats, link }: { channel: Channel; chats: Chats; link?: ChatLink }) {
  const t = useTranslations("chats");
  const format = useFormatter();
  const ago = useRelativeTime();
  const notify = useNotify();
  const create = useCreateChatCode();
  const update = useUpdateChatLink();
  const remove = useDeleteChatLink();
  const [code, setCode] = useState<ChatCode | null>(null);
  useChats(!!code && !link);
  const Icon = ICONS[channel];
  const name = t(channel);

  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex flex-wrap items-center gap-3">
        <Icon size={20} className="text-accent" aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <b className="block text-[13px] font-medium">{name}</b>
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
            onClick={() => create.mutate(channel, { onSuccess: setCode, onError: notify.error })}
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
        <p className="m-0 text-xs text-muted">{t(channel === "whatsapp" ? "whatsappNote" : "stopHint")}</p>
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
          <p className="m-0 text-xs">
            {channel === "telegram"
              ? chats.telegram?.bot
                ? t("sendTelegram", { code: code.code, bot: chats.telegram.bot })
                : t("sendTelegramNoBot", { code: code.code })
              : chats.whatsapp?.number
                ? t("sendWhatsapp", { code: code.code, number: chats.whatsapp.number })
                : t("sendWhatsappNoNumber", { code: code.code })}{" "}
            {t("expires", { time: format.dateTime(new Date(code.expires_at), { timeStyle: "short" }) })}
          </p>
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
