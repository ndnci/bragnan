"use client";

import { Alert, Button, Collapse } from "@mantine/core";
import {
  IconAlertTriangle,
  IconAt,
  IconHash,
  IconMessages,
  IconPlus,
  IconSparkles,
  IconUnlink,
  IconUser,
  IconUsersGroup,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useId, useState } from "react";
import { confirmAction } from "@/components/Confirm";
import {
  useChats,
  useContexts,
  useDeleteChatGroup,
  useUpdateChatGroup,
  useUpdateChatPlace,
  type ChatApp,
  type ChatGroup,
  type ChatLink,
  type ChatPlace,
} from "@/lib/api";
import { useRelativeTime } from "@/lib/time";
import { Select } from "../Select";
import { useNotify } from "./ui";

/** The value of "no topic chosen", which no topic of the memory has. */
const FOUND = "found";

/** The groups and topics of a linked chat app, each a conversation of its own (ADR-0186). */
export function ChatPlaces({ app, link }: { app: ChatApp; link: ChatLink }) {
  const t = useTranslations("chats.places");
  const [connecting, setConnecting] = useState(false);
  const id = useId();
  // While the steps are open, the group shows by itself once it is connected.
  const chats = useChats(connecting);
  const groups = (chats.data?.groups ?? []).filter((g) => g.link_id === link.id);
  const places = (chats.data?.places ?? []).filter((p) => p.link_id === link.id);
  const mine = places.filter((p) => !p.group_id);
  if (!app.groups && mine.length === 0) return null;

  return (
    <section className="flex flex-col gap-3 border-t border-line pt-3" aria-labelledby={`${id}-title`}>
      <div className="flex flex-wrap items-center gap-2">
        <div className="words">
          <h3 id={`${id}-title`} className="m-0 text-[13px] font-semibold">
            {t("title")}
          </h3>
          <p className="m-0 text-xs text-muted">{t("intro")}</p>
        </div>
        {app.groups && (
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            aria-expanded={connecting}
            aria-controls={`${id}-steps`}
            onClick={() => setConnecting((o) => !o)}
          >
            {t("connect")}
          </Button>
        )}
      </div>

      {app.groups && (
        <Collapse expanded={connecting} id={`${id}-steps`}>
          <Steps app={app} />
        </Collapse>
      )}
      {(connecting || groups.length > 0) && (
        <Alert
          color="yellow"
          variant="light"
          role="note"
          p="xs"
          icon={<IconAlertTriangle size={16} aria-hidden="true" />}
        >
          {t("everybody")}
        </Alert>
      )}

      {(groups.length > 0 || mine.length > 0) && (
        <ul className="m-0 flex list-none flex-col gap-3 p-0">
          {groups.map((g) => (
            <GroupRow key={g.id} group={g} places={places.filter((p) => p.group_id === g.id)} />
          ))}
          {mine.length > 0 && (
            <li className="flex flex-col gap-3 rounded-lg border border-line p-3">
              <span className="flex items-center gap-2 text-[13px] font-medium">
                <IconUser size={16} className="text-accent" aria-hidden="true" />
                {t("private")}
              </span>
              <Topics places={mine} />
            </li>
          )}
        </ul>
      )}
    </section>
  );
}

function Steps({ app }: { app: ChatApp }) {
  const t = useTranslations("chats.places");
  const channel = app.title;
  const steps = [
    app.address ? t("add", { address: app.address, channel }) : t("addAccount", { channel }),
    t("write", { command: app.connect }),
    t("shows"),
  ];
  // What some apps need before the assistant hears more than what mentions it.
  const hears = app.id === "telegram" || app.id === "discord" ? t(`hears.${app.id}`) : null;
  return (
    <div className="flex flex-col gap-2 rounded-lg border border-dashed border-line p-3 text-xs">
      <ol className="m-0 flex list-none flex-col gap-1 p-0">
        {steps.map((step, i) => (
          <li key={step} className="flex gap-2">
            <span className="font-semibold text-accent" aria-hidden="true">
              {i + 1}
            </span>
            <span>{step}</span>
          </li>
        ))}
      </ol>
      {hears && <p className="m-0 text-muted">{hears}</p>}
    </div>
  );
}

function GroupRow({ group, places }: { group: ChatGroup; places: ChatPlace[] }) {
  const t = useTranslations("chats.places");
  const ago = useRelativeTime();
  const notify = useNotify();
  const update = useUpdateChatGroup();
  const remove = useDeleteChatGroup();
  const name = group.title || t("unnamed");
  return (
    <li className="flex flex-col gap-3 rounded-lg border border-line p-3">
      <div className="flex flex-wrap items-center gap-2">
        <IconUsersGroup size={16} className="text-accent" aria-hidden="true" />
        <div className="words">
          <b className="text-[13px] font-medium">{name}</b>
          <small className="block text-[11px] text-muted">
            {t("since", { date: ago(group.created_at) })}
          </small>
        </div>
        <Button
          size="compact-sm"
          variant="subtle"
          color="red"
          leftSection={<IconUnlink size={14} aria-hidden="true" />}
          loading={remove.isPending}
          onClick={async () => {
            if (
              !(await confirmAction({
                message: t("disconnectConfirm", { group: name }),
                confirmLabel: t("disconnect"),
              }))
            )
              return;
            remove.mutate(group.id, {
              onSuccess: () => notify.saved(t("disconnected")),
              onError: notify.error,
            });
          }}
        >
          {t("disconnect")}
        </Button>
      </div>
      <Select
        className="max-w-md"
        size="sm"
        label={t("answers")}
        allowDeselect={false}
        disabled={update.isPending}
        value={group.every_message ? "all" : "mention"}
        data={[
          { value: "all", label: t("all"), hint: t("allHint"), icon: <IconMessages size={16} /> },
          { value: "mention", label: t("mention"), hint: t("mentionHint"), icon: <IconAt size={16} /> },
        ]}
        onChange={(v) =>
          update.mutate({ id: group.id, every_message: v === "all" }, { onError: notify.error })
        }
      />
      {places.length > 0 && <Topics places={places} />}
    </li>
  );
}

/** The topics somebody wrote in, each with the topic of their memory it is about. */
function Topics({ places }: { places: ChatPlace[] }) {
  const t = useTranslations("chats.places");
  const ago = useRelativeTime();
  const notify = useNotify();
  const subjects = useContexts(false);
  const update = useUpdateChatPlace();
  const data = [
    { value: FOUND, label: t("found"), hint: t("foundHint"), icon: <IconSparkles size={16} /> },
    ...(subjects.data ?? [])
      .filter((c) => !c.merged_into)
      .map((c) => ({ value: c.id, label: c.title, icon: <IconHash size={16} /> })),
  ];
  return (
    <div className="flex flex-col gap-2">
      <p className="m-0 text-xs text-muted">{t("subjects")}</p>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {places.map((p) => {
          const name = p.topic ? p.title || t("unnamedTopic") : t("outside");
          return (
            <li key={p.id} className="flex flex-wrap items-center gap-2">
              <div className="words">
                <span className="text-[13px]">{name}</span>
                <small className="block text-[11px] text-muted">
                  {t("used", { date: ago(p.last_used_at) })}
                </small>
              </div>
              <Select
                className="w-full sm:w-64"
                size="xs"
                aria-label={t("subjectOf", { topic: name })}
                allowDeselect={false}
                value={p.context_id ?? FOUND}
                data={data}
                onChange={(v) =>
                  update.mutate(
                    { id: p.id, context_id: v === FOUND ? null : v },
                    { onError: notify.error },
                  )
                }
              />
            </li>
          );
        })}
      </ul>
    </div>
  );
}
