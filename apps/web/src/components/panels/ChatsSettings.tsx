"use client";

import { Button, CopyButton, PasswordInput, Switch, TextInput } from "@mantine/core";
import { useMediaQuery } from "@mantine/hooks";
import { IconExternalLink, IconLink, IconTrash } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { InfoBadge, SubmitButton } from "@/components/Explain";
import { opens } from "@/lib/access";
import {
  useChatApps,
  useChats,
  useCreateChatCode,
  useCreateChatDestination,
  useDeleteChatLink,
  useMe,
  useUpdateChatLink,
  type ChatApp,
  type ChatCode,
  type ChatLink,
} from "@/lib/api";
import {
  CHAT_ICONS,
  DESTINATION_APPS,
  linkText,
  OTHER_CHAT_ICON,
  SECRET_DESTINATIONS,
  split,
} from "@/lib/chatApps";
import { PHONE } from "@/lib/screen";
import { useRelativeTime } from "@/lib/time";
import { QrCode } from "../QrCode";
import { ChatPlaces } from "./ChatPlaces";
import { OpenOption } from "./OptionsSettings";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";
import { saidHere } from "@/lib/errors";

/** My Bragnan → Chats (C-002, ADR-0101): talk to the assistant from the chat apps of this server. */
export function ChatsSettings() {
  const t = useTranslations("chats");
  const format = useFormatter();
  const role = useMe().data?.role;
  const apps = useChatApps();
  const chats = useChats();
  const { linkable, others, notifying } = split(apps.data ?? []);
  const names = (list: ChatApp[], type: "conjunction" | "disjunction") =>
    format.list(
      list.map((a) => a.title),
      { type },
    );

  return (
    <Card id="chats" title={t("title")} intro={t("intro")}>
      {!apps.data || !chats.data ? (
        <ListSkeleton rows={2} />
      ) : linkable.length === 0 && notifying.length === 0 ? (
        <>
          <Empty>{t("none", { apps: names(others, "disjunction") })}</Empty>
          <OpenOption section="chatApps" />
        </>
      ) : (
        <>
          {linkable.length > 0 && (
            <ul className="m-0 flex list-none flex-col gap-3 p-0">
              {linkable.map((app) => (
                <ChannelRow
                  key={app.id}
                  app={app}
                  link={chats.data.links.find((l) => l.channel === app.id)}
                />
              ))}
            </ul>
          )}
          {notifying.length > 0 && (
            <section className="flex flex-col gap-2" aria-labelledby="chats-notify-only">
              <h3 id="chats-notify-only" className="m-0 text-[13px] font-semibold">
                {t("notifyOnly")}
              </h3>
              <p className="m-0 text-xs text-muted">{t("notifyOnlyIntro")}</p>
              <ul className="m-0 flex list-none flex-col gap-3 p-0">
                {notifying.map((app) => (
                  <DestinationRow
                    key={app.id}
                    app={app}
                    link={chats.data.links.find((l) => l.channel === app.id)}
                  />
                ))}
              </ul>
            </section>
          )}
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
  const phone = useMediaQuery(PHONE);

  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex flex-wrap items-center gap-3">
        <Icon size={20} className="mt-0.5 self-start text-accent" aria-hidden="true" />
        <div className="words">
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
      {link && <ChatPlaces app={app} link={link} />}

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
            <div className="flex flex-wrap items-center gap-3">
              {/* On the phone itself, the button does it. */}
              {!phone && <QrCode value={code.url} alt={t("qr", { channel: name })} size={132} />}
              <div className="flex words flex-col items-start gap-2">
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
                {!phone && <p className="m-0 text-xs text-muted">{t("scan", { channel: name })}</p>}
              </div>
            </div>
          )}
        </div>
      )}
    </li>
  );
}

/** The code of a refusal of the destination, when the server named it. */
function destinationCode(err: unknown): string | null {
  if (!(err instanceof ApiError)) return null;
  const code = err.fields.find((f) => f.field === "destination")?.code;
  if (code) saidHere(err, "destination");
  return code ?? null;
}

/** An app that only receives notifications (ADR-0106): the person says where it sends them. */
function DestinationRow({ app, link }: { app: ChatApp; link?: ChatLink }) {
  const t = useTranslations("chats");
  const ago = useRelativeTime();
  const notify = useNotify();
  const create = useCreateChatDestination();
  const remove = useDeleteChatLink();
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState("");
  const [secret, setSecret] = useState<string | null>(null);
  const Icon = CHAT_ICONS[app.id] ?? OTHER_CHAT_ICON;
  const name = app.title;
  const own = (DESTINATION_APPS as readonly string[]).includes(app.id) ? app.id : "other";
  const words = (key: string) =>
    t(`destinations.${own}.${key}`, { address: app.address ?? name, channel: name });
  const code = destinationCode(create.error);
  const error = !code
    ? undefined
    : code === "invalid"
      ? words("invalid")
      : t.has(`destinationErrors.${code}`)
        ? t(`destinationErrors.${code}`, { address: app.address ?? name, channel: name })
        : words("invalid");
  const Input = SECRET_DESTINATIONS.includes(app.id) ? PasswordInput : TextInput;
  const open = !link || editing;

  const save = () =>
    create.mutate(
      { channel: app.id, destination: value.trim() },
      {
        onSuccess: (r) => {
          setSecret(r.secret ?? null);
          setEditing(false);
          setValue("");
          notify.saved(t("saved"));
        },
        onError: (e) => {
          if (!destinationCode(e)) notify.error(e);
        },
      },
    );

  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex flex-wrap items-center gap-3">
        <Icon size={20} className="mt-0.5 self-start text-accent" aria-hidden="true" />
        <div className="words">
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
              ? t("sendsTo", { name: link.display_name || name, date: ago(link.created_at) })
              : t("notSet")}
          </small>
        </div>
        {link && !editing && (
          <>
            <Button size="compact-sm" variant="default" onClick={() => setEditing(true)}>
              {t("change")}
            </Button>
            <Button
              size="compact-sm"
              variant="subtle"
              color="red"
              leftSection={<IconTrash size={14} aria-hidden="true" />}
              loading={remove.isPending}
              onClick={async () => {
                if (
                  !(await confirmAction({
                    message: t("stopConfirm", { channel: name }),
                    confirmLabel: t("stopSending"),
                  }))
                )
                  return;
                remove.mutate(link.id, {
                  onSuccess: () => {
                    setSecret(null);
                    notify.saved(t("stopped", { channel: name }));
                  },
                  onError: notify.error,
                });
              }}
            >
              {t("stopSending")}
            </Button>
          </>
        )}
      </div>

      {open && (
        <form
          className="flex flex-col gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (value.trim()) save();
          }}
        >
          <Input
            label={words("label")}
            description={words("hint")}
            placeholder={words("placeholder")}
            value={value}
            onChange={(e) => setValue(e.currentTarget.value)}
            error={error}
            autoComplete="off"
            spellCheck={false}
          />
          <div className="flex flex-wrap gap-2">
            <SubmitButton size="compact-sm" loading={create.isPending} disabled={!value.trim()}>
              {t("save")}
            </SubmitButton>
            {editing && (
              <Button
                size="compact-sm"
                variant="subtle"
                onClick={() => {
                  setEditing(false);
                  setValue("");
                  create.reset();
                }}
              >
                {t("cancel")}
              </Button>
            )}
          </div>
        </form>
      )}

      {secret && (
        <div
          className="flex flex-col gap-2 rounded-lg border border-dashed border-line p-3"
          aria-live="polite"
        >
          <b className="text-xs">{t("secretTitle")}</b>
          <div className="flex flex-wrap items-center gap-3">
            <code className="break-all text-xs">{secret}</code>
            <CopyButton value={secret}>
              {({ copied, copy }) => (
                <Button size="compact-xs" variant="default" onClick={copy}>
                  {copied ? t("copied") : t("copy")}
                </Button>
              )}
            </CopyButton>
          </div>
          <p className="m-0 text-xs text-muted">{t("secretHint")}</p>
          <div>
            <Button size="compact-xs" variant="subtle" onClick={() => setSecret(null)}>
              {t("secretDone")}
            </Button>
          </div>
        </div>
      )}
    </li>
  );
}
