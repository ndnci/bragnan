"use client";

import { ActionIcon, Button, Indicator, Popover, Tooltip } from "@mantine/core";
import { IconBell, IconChecks, IconShieldQuestion, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { DisabledReason, InfoBadge } from "./Explain";
import { ListSkeleton } from "./panels/ui";
import {
  useDecideApproval,
  useDeleteNotification,
  useInbox,
  useInboxCount,
  useMarkRead,
  usePendingApprovals,
} from "@/lib/api";
import { openSubject, useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";

/** The notification inbox (T-003): a bell with the unread count, approvals included. */
export function Inbox() {
  const t = useTranslations("inbox");
  const ago = useRelativeTime();
  const open = useUi((s) => s.inboxOpen);
  const setOpen = useUi((s) => s.setInboxOpen);
  const count = useInboxCount();
  const inbox = useInbox(open);
  const markRead = useMarkRead();
  const remove = useDeleteNotification();
  const unread = (count.data?.unread ?? 0) + (count.data?.pending_approvals ?? 0);
  const label = unread > 0 ? t("labelCount", { count: unread }) : t("label");

  return (
    <Popover
      opened={open}
      onChange={setOpen}
      width={360}
      position="bottom-end"
      // Fixed like the bar it hangs from, so that it never widens a phone's page (see Header).
      floatingStrategy="fixed"
      shadow="md"
      radius="lg"
      // Opened from the sphere's badge too: focus moves in, so Escape closes it from the keyboard.
      trapFocus
      returnFocus
    >
      <Popover.Target>
        <Tooltip label={label} disabled={open}>
          <Indicator
            disabled={unread === 0}
            label={unread > 99 ? "99+" : unread}
            size={16}
            offset={6}
            color="accent"
          >
            <ActionIcon
              variant="default"
              size={40}
              radius={13}
              aria-label={label}
              aria-expanded={open}
              data-guide="inbox"
              onClick={() => setOpen(!open)}
            >
              <IconBell size={20} stroke={1.6} />
            </ActionIcon>
          </Indicator>
        </Tooltip>
      </Popover.Target>
      <Popover.Dropdown p={0}>
        <div className="flex items-center justify-between gap-3 border-b border-line px-4 py-3">
          <h2 className="m-0 text-[15px] font-semibold">{t("title")}</h2>
          <DisabledReason reason={(count.data?.unread ?? 0) === 0 ? t("allRead") : null}>
            <Button
              size="compact-xs"
              variant="subtle"
              leftSection={<IconChecks size={14} />}
              disabled={(count.data?.unread ?? 0) === 0}
              loading={markRead.isPending}
              onClick={() => markRead.mutate(undefined)}
            >
              {t("markAll")}
            </Button>
          </DisabledReason>
        </div>
        <div className="flex max-h-[420px] flex-col gap-2 overflow-y-auto p-3">
          {(count.data?.pending_approvals ?? 0) > 0 && <Approvals enabled={open} />}
          {!inbox.data ? (
            <ListSkeleton />
          ) : inbox.data.items.length === 0 ? (
            <p className="m-0 px-1 py-2 text-xs text-muted">{t("empty")}</p>
          ) : (
            <ul className="m-0 flex list-none flex-col gap-2 p-0">
              {inbox.data.items.map((n) => {
                const subject = n.subject as { kind?: string; id?: string };
                const kind = t.has(`kinds.${n.kind}`) ? t(`kinds.${n.kind}`) : n.kind;
                return (
                  <li
                    key={n.id}
                    className={`flex items-start gap-2 rounded-xl border border-line px-3 py-2 ${n.read_at ? "bg-transparent" : "bg-bg"}`}
                  >
                    {!n.read_at && (
                      <span
                        className="mt-[7px] h-2 w-2 shrink-0 rounded-full bg-[var(--accent)]"
                        aria-label={t("unread")}
                      />
                    )}
                    <button
                      type="button"
                      className="min-w-0 flex-1 cursor-pointer text-left"
                      onClick={() => {
                        if (!n.read_at) markRead.mutate([n.id]);
                        if (openSubject(subject)) setOpen(false);
                      }}
                    >
                      <span className="block text-[11px] text-muted">
                        {kind} · {ago(n.created_at)}
                      </span>
                      <span className="block text-sm">{n.title}</span>
                      {n.body && <span className="block text-xs text-muted">{n.body}</span>}
                    </button>
                    <ActionIcon
                      size="sm"
                      variant="subtle"
                      color="gray"
                      aria-label={t("delete")}
                      onClick={() => remove.mutate(n.id)}
                    >
                      <IconX size={14} />
                    </ActionIcon>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </Popover.Dropdown>
    </Popover>
  );
}

/** Actions waiting for the user's answer; "always" and "for a day" are offered in the run itself. */
function Approvals({ enabled }: { enabled: boolean }) {
  const t = useTranslations("inbox");
  const tr = useTranslations("run.approval");
  const approvals = usePendingApprovals(enabled);
  const decide = useDecideApproval();
  if (!approvals.data || approvals.data.length === 0) return null;
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("approvalsTitle")}>
      {approvals.data.map((a) => (
        <li key={a.id} className="flex flex-col gap-2 rounded-xl border border-accent/40 bg-bg px-3 py-2">
          <div className="flex items-center gap-2">
            <IconShieldQuestion size={16} className="shrink-0 text-accent" aria-hidden="true" />
            <span className="min-w-0 flex-1 text-sm font-medium">{tr("title", { action: a.title })}</span>
            <InfoBadge
              info={tr(`riskInfo.${a.risk}`)}
              size="xs"
              variant="light"
              color={a.risk === "critical" ? "red" : "yellow"}
            >
              {tr(`risk.${a.risk}`)}
            </InfoBadge>
          </div>
          <p className="m-0 whitespace-pre-wrap break-words text-xs text-muted">{a.summary}</p>
          {a.reason === "outside_content" && (
            <p className="m-0 text-[11px] text-muted">{tr("outsideContent")}</p>
          )}
          <div className="flex justify-end gap-2">
            <Button
              size="compact-xs"
              variant="default"
              disabled={decide.isPending}
              onClick={() => decide.mutate({ id: a.id, approve: false })}
            >
              {tr("deny")}
            </Button>
            <Button
              size="compact-xs"
              loading={decide.isPending}
              onClick={() => decide.mutate({ id: a.id, approve: true, remember: "once" })}
            >
              {tr("approve")}
            </Button>
          </div>
        </li>
      ))}
    </ul>
  );
}
