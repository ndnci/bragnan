"use client";

import { ActionIcon, Button, Indicator, SegmentedControl, TextInput, Tooltip } from "@mantine/core";
import { Popover } from "@/components/Popover";
import {
  IconAlarm,
  IconAlarmPlus,
  IconApps,
  IconBrandGithub,
  IconArrowLeft,
  IconBell,
  IconBellOff,
  IconChecklist,
  IconChecks,
  IconClock,
  IconFiles,
  IconInbox,
  IconRadar,
  IconRobot,
  IconSettings,
  IconShieldQuestion,
  IconTrash,
  IconUsers,
  IconX,
  IconSparkles,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type ComponentType } from "react";
import { confirmAction } from "./Confirm";
import { ApprovalCard, type Asked } from "./run/ApprovalCard";
import { ProposalCard } from "./run/Proposal";
import { DisabledReason, Explained, InfoBadge, SubmitButton } from "./Explain";
import { Markdown } from "./Markdown";
import { FormActions, FormModal, useFormOpen } from "./FormModal";
import { HabitProposals } from "./HabitProposals";
import { ListSkeleton, useNotify } from "./panels/ui";
import {
  useAskedProposals,
  useCreateReminder,
  useDeleteNotification,
  useDeleteReminder,
  useInboxCount,
  useMarkRead,
  useMarkSubjectRead,
  usePendingApprovals,
  useReminders,
  useSetSubjectDelivery,
  useSubjectInbox,
  useSubjects,
  type ReminderRepeat,
  type Subject,
  type SubjectDelivery,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { openSubject, useUi, useInboxRoute } from "@/lib/store";
import {
  defaultReminderTime,
  digestHours,
  subjectName,
  subjectPreview,
  themeOf,
  type Theme,
} from "@/lib/subjects";
import { useRelativeTime } from "@/lib/time";
import { useTimeZone, zonedParts, zonedToIso } from "@/lib/zoned";
import { DateTimeField } from "./DateField";
import { Select } from "./Select";
import { WaitingReminder } from "./WaitingReminder";

const THEME_ICONS: Record<Theme, ComponentType<{ size?: number; stroke?: number }>> = {
  approvals: IconShieldQuestion,
  reminders: IconAlarm,
  tasks: IconChecklist,
  people: IconUsers,
  files: IconFiles,
  apps: IconApps,
  github: IconBrandGithub,
  system: IconSettings,
  general: IconInbox,
};

function SubjectIcon({ subject }: { subject: Subject }) {
  const theme = themeOf(subject);
  const Icon = theme ? THEME_ICONS[theme] : subject.purpose === "alert" ? IconRadar : IconRobot;
  return (
    <span
      className="grid h-8 w-8 shrink-0 place-items-center rounded-lg bg-bg text-accent"
      aria-hidden="true"
    >
      <Icon size={16} stroke={1.7} />
    </span>
  );
}

/**
 * The inbox (T-003, ADR-0068): a bell with the unread count, approvals first, then one line per
 * subject (an automation or a theme). A subject opens on its messages, how they reach the person
 * (at once, a daily digest, or silently) and, for reminders, the coming ones.
 */
export function Inbox() {
  const t = useTranslations("inbox");
  const at = useInboxRoute();
  const open = at !== false;
  // Its content stays while it closes.
  const [last, setLast] = useState(at);
  if (open && last !== at) setLast(at);
  const subject = typeof last === "string" ? last : null;
  const setOpen = useUi((s) => s.setInboxOpen);
  const setSubject = useUi((s) => s.openInboxSubject);
  const formOpen = useFormOpen();
  const count = useInboxCount();
  const unread =
    (count.data?.unread ?? 0) + (count.data?.pending_approvals ?? 0) + (count.data?.pending_proposals ?? 0);
  const label = unread > 0 ? t("labelCount", { count: unread }) : t("label");

  return (
    <Popover
      opened={open}
      onChange={setOpen}
      width={380}
      position="bottom-end"
      // Fixed like the bar it hangs from, so that it never widens a phone's page (see Header).
      floatingStrategy="fixed"
      shadow="md"
      radius="lg"
      // Under the modals (z-index 200), so a form opened from here (a new reminder) lies on top.
      zIndex={190}
      // A form opened from the inbox (a new reminder) lies outside it: using it keeps the inbox open.
      closeOnClickOutside={!formOpen}
      closeOnEscape={!formOpen}
      // Opened from the sphere's badge too: focus moves in, so Escape closes it from the keyboard.
      trapFocus={!formOpen}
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
        {subject ? (
          <SubjectView id={subject} onBack={() => setSubject(null)} onLeave={() => setOpen(false)} />
        ) : (
          <SubjectList enabled={open} onOpen={setSubject} />
        )}
      </Popover.Dropdown>
    </Popover>
  );
}

function SubjectList({ enabled, onOpen }: { enabled: boolean; onOpen: (id: string) => void }) {
  const t = useTranslations("inbox");
  const ago = useRelativeTime();
  const count = useInboxCount();
  const subjects = useSubjects(enabled);
  const markRead = useMarkRead();
  const [reminding, setReminding] = useState(false);
  return (
    <>
      {/* Where a language needs the room, the button goes under the title, which stays on one line. */}
      <div className="flex flex-wrap items-center justify-end gap-x-2 gap-y-1 border-b border-line px-4 py-3">
        <h2 className="m-0 flex-1 text-[15px] font-semibold whitespace-nowrap">{t("title")}</h2>
        <Tooltip label={t("reminders.new")}>
          <ActionIcon
            variant="subtle"
            color="gray"
            aria-label={t("reminders.new")}
            onClick={() => setReminding(true)}
          >
            <IconAlarmPlus size={16} />
          </ActionIcon>
        </Tooltip>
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
      <div className="flex max-h-[460px] flex-col gap-2 overflow-y-auto p-3">
        {(count.data?.pending_approvals ?? 0) > 0 && <Approvals enabled={enabled} />}
        {(count.data?.pending_proposals ?? 0) > 0 && <Proposals enabled={enabled} />}
        <HabitProposals enabled={enabled} />
        {!subjects.data ? (
          <ListSkeleton />
        ) : subjects.data.length === 0 ? (
          <p className="m-0 px-1 py-2 text-xs text-muted">{t("subjects.empty")}</p>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-1 p-0" aria-label={t("subjects.title")}>
            {subjects.data.map((s) => {
              const name = subjectName(s, (k) => t(`subjects.${k}`));
              return (
                <li key={s.id}>
                  <button
                    type="button"
                    className="flex w-full cursor-pointer items-center gap-3 rounded-xl border border-transparent px-2 py-2 text-start hover:border-line focus-visible:border-line"
                    aria-label={t("subjects.open", { name })}
                    onClick={() => onOpen(s.id)}
                  >
                    <SubjectIcon subject={s} />
                    <span className="min-w-0 flex-1">
                      <span className="flex items-center gap-1.5">
                        <span className={`truncate text-sm ${s.unread > 0 ? "font-semibold" : ""}`}>
                          {name}
                        </span>
                        <DeliveryMark subject={s} />
                      </span>
                      <span className="block truncate text-xs text-muted">
                        {subjectPreview(s, name)}
                        {s.last_at ? ` · ${ago(s.last_at)}` : ""}
                      </span>
                    </span>
                    {s.unread > 0 && (
                      <span
                        className="min-w-[22px] rounded-full bg-[var(--accent)] px-1.5 text-center text-[11px] font-semibold leading-[20px] text-white"
                        aria-label={t("subjects.unreadCount", { count: s.unread })}
                      >
                        {s.unread > 99 ? "99+" : s.unread}
                      </span>
                    )}
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </div>
      <FormModal
        opened={reminding}
        onClose={() => setReminding(false)}
        title={t("reminders.title")}
        size="md"
      >
        <NewReminderForm onDone={() => setReminding(false)} />
      </FormModal>
    </>
  );
}

/** A small mark next to a subject that does not notify at once, explained on hover or focus. */
function DeliveryMark({ subject }: { subject: Subject }) {
  const t = useTranslations("inbox.subjects.delivery");
  if (subject.delivery === "immediate") return null;
  const hour = `${String(subject.digest_hour).padStart(2, "0")}:00`;
  const info = subject.delivery === "silent" ? t("silentInfo") : t("digestInfo", { hour });
  const Icon = subject.delivery === "silent" ? IconBellOff : IconClock;
  return (
    <Tooltip label={info} multiline w={240} events={{ hover: true, focus: true, touch: true }}>
      <span className="inline-flex text-muted" role="img" aria-label={info}>
        <Icon size={13} />
      </span>
    </Tooltip>
  );
}

function SubjectView({ id, onBack, onLeave }: { id: string; onBack: () => void; onLeave: () => void }) {
  const tips = useTranslations("tips");
  const t = useTranslations("inbox");
  const ago = useRelativeTime();
  const subjects = useSubjects(true);
  const inbox = useSubjectInbox(id);
  const markSubject = useMarkSubjectRead();
  const markRead = useMarkRead();
  const remove = useDeleteNotification();
  const openAutomation = useUi((s) => s.openAutomation);
  const go = useUi((s) => s.go);
  const subject = subjects.data?.find((s) => s.id === id);
  const name = subject ? subjectName(subject, (k) => t(`subjects.${k}`)) : "";

  return (
    <>
      <div className="flex items-center gap-2 border-b border-line px-3 py-3">
        <Tooltip label={t("subjects.back")}>
          <ActionIcon variant="subtle" color="gray" aria-label={t("subjects.back")} onClick={onBack}>
            <IconArrowLeft size={16} />
          </ActionIcon>
        </Tooltip>
        <h2 className="m-0 min-w-0 flex-1 truncate text-[15px] font-semibold">{name}</h2>
        {subject?.purpose === "alert" && (
          <InfoBadge info={t("subjects.alertInfo")} size="xs" variant="light" color="accent">
            {t("subjects.alert")}
          </InfoBadge>
        )}
        <DisabledReason reason={subject && subject.unread === 0 ? t("allRead") : null}>
          <Button
            size="compact-xs"
            variant="subtle"
            leftSection={<IconChecks size={14} />}
            disabled={!subject || subject.unread === 0}
            loading={markSubject.isPending}
            onClick={() => markSubject.mutate(id)}
          >
            {t("subjects.markRead")}
          </Button>
        </DisabledReason>
      </div>
      <div className="flex max-h-[460px] flex-col gap-3 overflow-y-auto p-3">
        {subject && <DeliveryChoice subject={subject} />}
        {subject?.automation_id && (
          <div className="flex flex-wrap gap-2">
            <Button
              size="compact-xs"
              variant="default"
              onClick={() => {
                openAutomation(subject.automation_id!);
                onLeave();
              }}
            >
              {t("subjects.openAutomation")}
            </Button>
            <Button
              size="compact-xs"
              variant="light"
              leftSection={<IconSparkles size={14} aria-hidden="true" />}
              onClick={() => {
                go({ panel: "automations", automation: subject.automation_id!, ask: true });
                onLeave();
              }}
            >
              {t("subjects.askAutomation")}
            </Button>
          </div>
        )}
        {subject?.key === "reminders" && <ComingReminders />}
        {!inbox.data ? (
          <ListSkeleton />
        ) : inbox.data.items.length === 0 ? (
          <p className="m-0 px-1 py-2 text-xs text-muted">{t("empty")}</p>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("subjects.messages", { name })}>
            {inbox.data.items.map((n) => {
              const about = n.subject as { kind?: string; id?: string; url?: string; run?: string };
              // The name is at the top already.
              const named = n.title.trim() === name.trim() && !!n.body;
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
                  <div className="min-w-0 flex-1">
                    <button
                      type="button"
                      className="w-full cursor-pointer text-start"
                      onClick={() => {
                        if (!n.read_at) markRead.mutate([n.id]);
                        if (openSubject(about)) onLeave();
                      }}
                    >
                      <span className="block text-[11px] text-muted">
                        {kind} · {ago(n.created_at)}
                      </span>
                      {!named && <span className="block text-sm">{n.title}</span>}
                      {n.body && !n.markdown && (
                        <span className="block whitespace-pre-wrap break-words text-xs text-muted">
                          {n.body}
                        </span>
                      )}
                    </button>
                    {n.body && n.markdown && (
                      <Markdown source={n.body} className="mt-1 text-[13px] text-muted" />
                    )}
                    {about.run && (
                      <Explained info={tips("openStopped")}>
                        <Button
                          size="compact-xs"
                          variant="light"
                          className="mt-2"
                          onClick={() => {
                            if (!n.read_at) markRead.mutate([n.id]);
                            go({ panel: null, request: about.run! });
                            onLeave();
                          }}
                        >
                          {t("openRequest")}
                        </Button>
                      </Explained>
                    )}
                    <WaitingReminder id={n.id} next={n.next_reminder_at} settled={n.settled} />
                  </div>
                  <Tooltip label={t("delete")}>
                    <ActionIcon
                      size="sm"
                      variant="subtle"
                      color="gray"
                      aria-label={t("delete")}
                      onClick={() => remove.mutate(n.id)}
                    >
                      <IconX size={14} />
                    </ActionIcon>
                  </Tooltip>
                </li>
              );
            })}
          </ul>
        )}
      </div>
    </>
  );
}

/** How a subject's messages reach the person: at once, one daily digest, or silently. */
function DeliveryChoice({ subject }: { subject: Subject }) {
  const t = useTranslations("inbox.subjects.delivery");
  const notify = useNotify();
  const save = useSetSubjectDelivery();
  const change = (delivery: SubjectDelivery, digest_hour?: number) =>
    save.mutate({ id: subject.id, delivery, digest_hour }, { onError: notify.error });
  const hour = `${String(subject.digest_hour).padStart(2, "0")}:00`;
  return (
    <div className="flex flex-col gap-2 rounded-xl border border-line px-3 py-2">
      <span className="text-xs font-medium" id={`delivery-${subject.id}`}>
        {t("label")}
      </span>
      <SegmentedControl
        size="xs"
        fullWidth
        aria-labelledby={`delivery-${subject.id}`}
        value={subject.delivery}
        disabled={save.isPending}
        onChange={(v) => change(v as SubjectDelivery)}
        data={[
          { value: "immediate", label: t("immediate") },
          { value: "digest", label: t("digest") },
          { value: "silent", label: t("silent") },
        ]}
      />
      <div className="flex items-center gap-2">
        <p className="m-0 flex-1 text-[11px] text-muted">
          {subject.delivery === "immediate"
            ? t("immediateInfo")
            : subject.delivery === "digest"
              ? t("digestInfo", { hour })
              : t("silentInfo")}
        </p>
        {subject.delivery === "digest" && (
          <Select
            size="xs"
            w={110}
            aria-label={t("hour")}
            value={String(subject.digest_hour)}
            data={digestHours()}
            allowDeselect={false}
            disabled={save.isPending}
            // Inside the inbox, which a click outside of it closes.
            comboboxProps={{ withinPortal: false }}
            onChange={(v) => v && change("digest", Number(v))}
          />
        )}
      </div>
    </div>
  );
}

function ComingReminders() {
  const t = useTranslations("inbox.reminders");
  const format = useFormatter();
  const notify = useNotify();
  const reminders = useReminders(true);
  const remove = useDeleteReminder();
  const [adding, setAdding] = useState(false);
  return (
    <section className="flex flex-col gap-2 rounded-xl border border-line px-3 py-2" aria-label={t("coming")}>
      <div className="flex items-center justify-between gap-2">
        <span className="text-xs font-medium">{t("coming")}</span>
        <Button
          size="compact-xs"
          variant="light"
          leftSection={<IconAlarmPlus size={14} />}
          onClick={() => setAdding(true)}
        >
          {t("new")}
        </Button>
      </div>
      {!reminders.data ? null : reminders.data.length === 0 ? (
        <p className="m-0 text-[11px] text-muted">{t("none")}</p>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-1 p-0">
          {reminders.data.map((r) => (
            <li key={r.id} className="flex items-center gap-2 text-xs">
              <span className="min-w-0 flex-1">
                <span className="block truncate">{r.text}</span>
                <span className="block text-[11px] text-muted">
                  {r.next_at
                    ? format.dateTime(new Date(r.next_at), {
                        dateStyle: "medium",
                        timeStyle: "short",
                        timeZone: r.timezone,
                      })
                    : ""}
                  {r.repeat !== "never" ? ` · ${t(`repeats.${r.repeat}`)}` : ""}
                </span>
              </span>
              <Tooltip label={t("delete")}>
                <ActionIcon
                  size="sm"
                  variant="subtle"
                  color="gray"
                  aria-label={t("deleteNamed", { text: r.text })}
                  data-does={t("delete")}
                  loading={remove.isPending && remove.variables === r.id}
                  onClick={async () => {
                    const asked = {
                      message: t("deleteConfirm", { text: r.text }),
                      confirmLabel: t("delete"),
                    };
                    if (await confirmAction(asked)) remove.mutate(r.id, { onError: notify.error });
                  }}
                >
                  <IconTrash size={14} />
                </ActionIcon>
              </Tooltip>
            </li>
          ))}
        </ul>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("title")} size="md">
        <NewReminderForm onDone={() => setAdding(false)} />
      </FormModal>
    </section>
  );
}

const REPEATS: ReminderRepeat[] = ["never", "daily", "weekdays", "weekly", "monthly"];

/** "Remind me Thursday at 9 to call the bank", as a form. */
function NewReminderForm({ onDone }: { onDone: () => void }) {
  const t = useTranslations("inbox.reminders");
  const notify = useNotify();
  const create = useCreateReminder();
  const errs = fieldErrors(create.error, useTranslations());
  const tz = useTimeZone();
  const [text, setText] = useState("");
  const [at, setAt] = useState(() => defaultReminderTime(zonedParts(new Date(), tz).date));
  const [repeat, setRepeat] = useState<ReminderRepeat>("never");
  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("title")}
      onSubmit={(e) => {
        e.preventDefault();
        create.mutate(
          { text, at: zonedToIso(at.slice(0, 10), at.slice(11, 16), tz), repeat, timezone: tz },
          {
            onSuccess: () => {
              notify.saved(t("set"));
              onDone();
            },
          },
        );
      }}
    >
      <TextInput
        data-autofocus
        label={t("text")}
        placeholder={t("textPlaceholder")}
        value={text}
        maxLength={300}
        error={errs.text}
        onChange={(e) => setText(e.currentTarget.value)}
      />
      <DateTimeField
        label={t("at")}
        date={at.slice(0, 10)}
        time={at.slice(11, 16)}
        near
        error={errs.at ?? errs.timezone}
        onChange={(date, time) => setAt(`${date}T${time}`)}
      />
      <Select
        label={t("repeat")}
        value={repeat}
        allowDeselect={false}
        onChange={(v) => setRepeat((v as ReminderRepeat | null) ?? "never")}
        data={REPEATS.map((r) => ({ value: r, label: t(`repeats.${r}`) }))}
      />
      <p className="m-0 text-xs text-muted">{t("tip")}</p>
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!text.trim() || !at} loading={create.isPending}>
          {t("create")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** Actions waiting for the person's answer, those asked at the same time together. */
function Approvals({ enabled }: { enabled: boolean }) {
  const t = useTranslations("inbox");
  const approvals = usePendingApprovals(enabled);
  // The oldest first, as they were asked.
  const batches = new Map<string, [Asked, ...Asked[]]>();
  for (const a of [...(approvals.data ?? [])].reverse()) {
    const asked: Asked = {
      id: a.id,
      tool: a.tool,
      title: a.title,
      risk: a.risk,
      summary: a.summary,
      shown: a.shown,
      canRemember: a.can_remember,
      service: a.service ?? null,
      automation: a.automation ?? null,
      question: a.question ?? null,
      reason: a.reason ?? null,
      reasonDetail: a.reason_detail ?? null,
      searchMissing: a.search_missing,
    };
    const batch = batches.get(a.batch_id);
    if (batch) batch.push(asked);
    else batches.set(a.batch_id, [asked]);
  }
  if (batches.size === 0) return null;
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("approvalsTitle")}>
      {[...batches].map(([id, asked]) => (
        <li key={id} className="rounded-xl border border-accent/40 bg-bg px-3 py-2">
          <ApprovalCard asked={asked} />
        </li>
      ))}
    </ul>
  );
}

/** Settings people asked for, for who may decide (ADR-0140). */
function Proposals({ enabled }: { enabled: boolean }) {
  const t = useTranslations("inbox");
  const { data } = useAskedProposals(enabled);
  if (!data?.length) return null;
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("proposalsTitle")}>
      {data.map((p) => (
        <li key={p.id}>
          <ProposalCard proposal={p} />
        </li>
      ))}
    </ul>
  );
}
