"use client";

import { Button, Switch, Table, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconAlertTriangle,
  IconBell,
  IconBellOff,
  IconCircleCheck,
  IconDeviceDesktop,
  IconMailForward,
  IconSend,
  IconTrash,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useCallback, useEffect, useState } from "react";
import { DisabledReason } from "@/components/Explain";
import { useCan } from "@/lib/access";
import {
  useAddPushDevice,
  useDeletePushDevice,
  useForgetPushDevice,
  useMe,
  useNotificationDeliveries,
  useNotificationSettings,
  usePushDevices,
  useSaveNotificationSettings,
  useSendTestNotification,
  type NotificationSettings,
} from "@/lib/api";
import {
  currentSubscription,
  fingerprint,
  onPushArrived,
  pushSupport,
  subscribe,
  unsubscribe,
  type PushSupport,
} from "@/lib/push";
import { FIRST_REMINDER, REMINDER_COUNTS, reminderTimes } from "@/lib/reminderTimes";
import { useUi } from "@/lib/store";
import { finished, testLines, type TestLine } from "@/lib/testDelivery";
import { useRelativeTime } from "@/lib/time";
import { useSure } from "@/lib/useSure";
import { DeviceIcon } from "../DeviceIcon";
import { OutgoingForm } from "./OutgoingSettings";
import { Card, Empty, PanelSkeleton, useNotify } from "./ui";
import { TimeField } from "../DateField";
import { Select } from "../Select";

/** The kinds people can tune per channel, in the order shown. */
const KINDS = [
  "task.assigned",
  "task.reminder",
  "task.worked",
  "task.unfinished",
  "goal.reached",
  "goal.paused",
  "call.over",
  "file.comment",
  "page.shared",
  "home.shared",
  "space.invited",
  "turn.yours",
  "person.birthday",
  "person.birthday_soon",
] as const;

const toTime = (m: number | null | undefined) =>
  m == null ? "" : `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
const fromTime = (s: string): number | null => {
  const m = /^(\d{2}):(\d{2})$/.exec(s);
  return m ? Number(m[1]) * 60 + Number(m[2]) : null;
};

/** How long a test waits for the worker before it says that nothing answered. */
const PATIENCE_MS = 45_000;

/** My Bragnan → Notifications (T-003): this browser, devices, a test, channels per kind, quiet hours, digest. */
export function NotificationsSettings() {
  const view = useNotificationSettings();
  const [here, setHere] = useState<string | null>(null);
  const devices = usePushDevices();
  if (!view.data) return <PanelSkeleton />;
  const { settings, available, reach, email_address: address } = view.data;
  const device = here ? devices.data?.find((d) => d.fingerprint === here) : undefined;
  return (
    <div className="flex flex-col gap-4">
      <ThisBrowser
        publicKey={view.data.push_public_key}
        settings={settings}
        registered={!!device}
        onEndpoint={setHere}
      />
      <TryIt
        possible={[reach.push, reach.email, reach.chat].includes("ready")}
        here={device?.id ?? null}
        address={address}
      />
      <ChannelsForm
        key={JSON.stringify(settings)}
        initial={settings}
        address={address}
        emailAvailable={available.email}
        chatAvailable={available.chat}
      />
    </div>
  );
}

/** Sends a test and says, for each device and channel, what really happened to it. */
function TryIt({ possible, here, address }: { possible: boolean; here: string | null; address: string }) {
  const t = useTranslations("notificationSettings");
  const notify = useNotify();
  const test = useSendTestNotification();
  const [late, setLate] = useState(false);
  const [arrived, setArrived] = useState<string[]>([]);
  const id = test.data?.id;
  const deliveries = useNotificationDeliveries(id, !late);
  useEffect(() => onPushArrived((n) => setArrived((all) => [...all, n])), []);
  useEffect(() => {
    if (!id) return;
    const timer = setTimeout(() => setLate(true), PATIENCE_MS);
    return () => clearTimeout(timer);
  }, [id]);

  const all = id ? (deliveries.data ?? []) : [];
  const lines = testLines(all, { here, arrived: !!id && arrived.includes(id), late });
  const waiting = test.isPending || (!!id && !late && !finished(all));
  const handed = (channel: string) => lines.some((l) => l.channel === channel && l.state === "delivered");
  return (
    <Card
      id="notif-test"
      title={t("try.title")}
      intro={t("try.intro")}
      actions={
        <DisabledReason reason={possible ? null : t("try.nothing")}>
          <Button
            size="compact-sm"
            variant="default"
            leftSection={<IconSend size={14} aria-hidden="true" />}
            loading={waiting}
            disabled={!possible}
            onClick={() => {
              setLate(false);
              test.mutate(undefined, { onError: notify.error });
            }}
          >
            {t("test")}
          </Button>
        </DisabledReason>
      }
    >
      {lines.length > 0 && (
        <div className="flex flex-col gap-2" role="status">
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("try.results")}>
            {lines.map((l) => (
              <Line key={l.key} line={l} address={address} />
            ))}
          </ul>
          {(handed("push") || lines.some((l) => l.state === "arrived")) && (
            <p className="m-0 text-xs text-muted">{t("try.unseen")}</p>
          )}
          {handed("email") && <p className="m-0 text-xs text-muted">{t("try.unseenEmail")}</p>}
        </div>
      )}
    </Card>
  );
}

function Line({ line: l, address }: { line: TestLine; address: string }) {
  const t = useTranslations("notificationSettings");
  const name = l.name ?? t(`channels.${l.channel}Short`);
  const failed = l.state === "failed" || l.state === "late";
  const said =
    l.state === "failed"
      ? t(`try.reasons.${l.reason ?? "other"}`, { status: l.status ?? 0, address })
      : l.state === "delivered"
        ? t(`try.delivered.${l.channel}`, { address })
        : t(`try.${l.state}`);
  const Mark = failed ? IconAlertTriangle : l.state === "waiting" ? IconSend : IconCircleCheck;
  return (
    <li className="flex items-start gap-2 text-[13px]" data-state={l.state}>
      <Mark
        size={17}
        className={`mt-px shrink-0 ${failed ? "text-danger" : l.state === "waiting" ? "text-muted" : "text-ok"}`}
        aria-hidden="true"
      />
      <span className="min-w-0">
        <b className="font-medium">{l.here ? t("try.thisBrowser", { name }) : name}</b>{" "}
        <span className={failed ? "" : "text-muted"}>{said}</span>
      </span>
    </li>
  );
}

function ThisBrowser({
  publicKey,
  settings,
  registered,
  onEndpoint,
}: {
  publicKey: string;
  settings: NotificationSettings;
  /** The server knows this very browser. */
  registered: boolean;
  onEndpoint: (fingerprint: string | null) => void;
}) {
  const t = useTranslations("notificationSettings");
  const ago = useRelativeTime();
  const notify = useNotify();
  const devices = usePushDevices();
  const add = useAddPushDevice();
  const sure = useSure();
  const remove = useDeletePushDevice();
  const forget = useForgetPushDevice();
  const save = useSaveNotificationSettings();
  const [support, setSupport] = useState<PushSupport>("unsupported");
  const [busy, setBusy] = useState(false);
  const setEndpoint = useCallback(
    async (endpoint: string | null) => onEndpoint(endpoint && (await fingerprint(endpoint))),
    [onEndpoint],
  );

  // Browser capabilities are only known after mounting.
  useEffect(() => {
    let alive = true;
    void currentSubscription().then((s) => {
      if (!alive) return;
      setSupport(pushSupport());
      void setEndpoint(s?.endpoint ?? null);
    });
    return () => {
      alive = false;
    };
  }, [setEndpoint]);

  const on = support === "granted" && registered;

  const turnOn = async () => {
    setBusy(true);
    try {
      const keys = await subscribe(publicKey);
      await add.mutateAsync(keys);
      await setEndpoint(keys.endpoint);
      // Turned on here, it must arrive here: not be held back by the switch for push below.
      if (!settings.push_enabled) await save.mutateAsync({ ...settings, push_enabled: true });
      notify.saved(t("browser.enabled"));
    } catch (e) {
      if (e instanceof Error && e.message === "permission") notify.warn(t("browser.denied"));
      else notify.error(e);
    } finally {
      setSupport(pushSupport());
      setBusy(false);
    }
  };
  const turnOff = async () => {
    setBusy(true);
    try {
      const ep = await unsubscribe();
      if (ep) await forget.mutateAsync(ep);
      await setEndpoint(null);
    } catch (e) {
      notify.error(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card id="notif-browser" title={t("browser.title")} intro={t("browser.intro")}>
      {support === "unsupported" || support === "insecure" ? (
        <Alert variant="light" color="gray">
          {t(`browser.${support}`)}
        </Alert>
      ) : support === "denied" ? (
        <Alert variant="light" color="yellow">
          {t("browser.blocked")}
        </Alert>
      ) : (
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="m-0 text-sm">{on ? t("browser.on") : t("browser.off")}</p>
          {on ? (
            <Button
              size="compact-sm"
              variant="default"
              leftSection={<IconBellOff size={14} aria-hidden="true" />}
              loading={busy}
              onClick={turnOff}
            >
              {t("browser.turnOff")}
            </Button>
          ) : (
            <Button
              size="compact-sm"
              leftSection={<IconBell size={14} aria-hidden="true" />}
              loading={busy}
              onClick={turnOn}
            >
              {t("browser.turnOn")}
            </Button>
          )}
        </div>
      )}
      <div className="flex flex-col gap-2">
        <h4 className="m-0 text-[13px] font-semibold">{t("devices.title")}</h4>
        {(devices.data ?? []).length === 0 ? (
          <Empty>{t("devices.none")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col divide-y divide-line p-0">
            {devices.data?.map((d) => (
              <li key={d.id} className="flex items-center gap-3 py-2">
                <DeviceIcon name={d.label} size={18} />
                <div className="min-w-0 flex-1">
                  <b className="block truncate text-[13px] font-medium">{d.label ?? d.service}</b>
                  <small className="block text-[11px] text-muted">
                    {d.service} ·{" "}
                    {d.last_success_at
                      ? t("devices.lastDelivery", { date: ago(d.last_success_at) })
                      : t("devices.never")}
                  </small>
                </div>
                <Tooltip label={t("devices.remove", { name: d.label ?? d.service })}>
                  <Button
                    size="compact-sm"
                    variant="subtle"
                    color="red"
                    aria-label={t("devices.remove", { name: d.label ?? d.service })}
                    loading={remove.isPending && remove.variables === d.id}
                    onClick={() =>
                      void sure("pushDevice", { name: d.label ?? d.service }, () =>
                        remove.mutate(d.id, { onError: notify.error }),
                      )
                    }
                  >
                    <IconTrash size={14} aria-hidden="true" />
                  </Button>
                </Tooltip>
              </li>
            ))}
          </ul>
        )}
      </div>
    </Card>
  );
}

type ChannelKey = "email" | "push" | "chat";

function ChannelsForm({
  initial,
  address,
  emailAvailable,
  chatAvailable,
}: {
  initial: NotificationSettings;
  address: string;
  emailAvailable: boolean;
  chatAvailable: boolean;
}) {
  const t = useTranslations("notificationSettings");
  const tc = useTranslations("common");
  const tk = useTranslations("inbox.kinds");
  const notify = useNotify();
  const save = useSaveNotificationSettings();
  const admin = useCan("connections");
  const noEmail = emailAvailable
    ? null
    : t(admin ? "channels.emailUnavailableAdmin" : "channels.emailUnavailable");
  const [s, setS] = useState<NotificationSettings>(initial);
  // And those turned off elsewhere (a proposal the person accepted, the terminal), to turn them on again.
  const others = Object.keys(initial.kinds ?? {}).filter((k) => !(KINDS as readonly string[]).includes(k));
  const kinds = [...KINDS, ...others] as Parameters<typeof tk>[0][];
  const nameOf = (k: (typeof kinds)[number]) => (tk.has(k) ? tk(k) : k);
  const format = useFormatter();
  const first = s.reminder_first_min ?? 60;
  const count = s.reminder_count ?? REMINDER_COUNTS.length;
  const wait = (minutes: number) =>
    minutes < 60
      ? t("reminders.minutes", { count: minutes })
      : minutes < 24 * 60
        ? t("reminders.hours", { count: minutes / 60 })
        : t("reminders.days", { count: minutes / (24 * 60) });
  const quiet = s.quiet_start != null && s.quiet_end != null;
  const set = (patch: Partial<NotificationSettings>) => setS((v) => ({ ...v, ...patch }));
  const columns: ChannelKey[] = chatAvailable ? ["push", "email", "chat"] : ["push", "email"];
  const channelOn = { push: s.push_enabled, email: s.email_enabled, chat: s.chat_enabled ?? true };
  const kindOn = (kind: string, channel: ChannelKey) => s.kinds?.[kind]?.[channel] !== false;
  const setKind = (kind: string, channel: ChannelKey, on: boolean) =>
    setS((v) => {
      const kinds = { ...(v.kinds ?? {}) };
      const entry = { ...(kinds[kind] ?? {}) };
      if (on) delete entry[channel];
      else entry[channel] = false;
      if (entry.email === undefined && entry.push === undefined && entry.chat === undefined)
        delete kinds[kind];
      else kinds[kind] = entry;
      return { ...v, kinds };
    });
  const hours = Array.from({ length: 24 }, (_, h) => ({ value: String(h), label: toTime(h * 60) }));

  return (
    <>
      <Card id="notif-channels" title={t("channels.title")} intro={t("channels.intro", { address })}>
        <div className="flex flex-col gap-3">
          <Switch
            color="accent"
            label={t("channels.push")}
            checked={s.push_enabled}
            onChange={(e) => set({ push_enabled: e.currentTarget.checked })}
          />
          <DisabledReason reason={s.email_enabled ? null : noEmail}>
            <Switch
              color="accent"
              label={t("channels.email")}
              description={noEmail ?? undefined}
              disabled={!!noEmail && !s.email_enabled}
              checked={s.email_enabled}
              onChange={(e) => set({ email_enabled: e.currentTarget.checked })}
            />
          </DisabledReason>
          {noEmail && admin && <SetUpEmail />}
          {chatAvailable && (
            <Switch
              color="accent"
              label={t("channels.chat")}
              description={t("channels.chatHint")}
              checked={channelOn.chat}
              onChange={(e) => set({ chat_enabled: e.currentTarget.checked })}
            />
          )}
        </div>
        <Table verticalSpacing={6} horizontalSpacing="sm" className="text-sm">
          <Table.Thead>
            <Table.Tr>
              <Table.Th>{t("channels.kind")}</Table.Th>
              {columns.map((c) => (
                <Table.Th key={c} className="w-24 text-center">
                  {t(`channels.${c}Short`)}
                </Table.Th>
              ))}
            </Table.Tr>
          </Table.Thead>
          <Table.Tbody>
            {kinds.map((k) => (
              <Table.Tr key={k}>
                <Table.Td>{nameOf(k)}</Table.Td>
                {columns.map((c) => (
                  <Table.Td key={c}>
                    <div className="flex justify-center">
                      <DisabledReason
                        reason={
                          channelOn[c] ? null : t("channels.channelOff", { channel: t(`channels.${c}Short`) })
                        }
                      >
                        <Switch
                          size="xs"
                          color="accent"
                          aria-label={`${nameOf(k)} · ${t(`channels.${c}Short`)}`}
                          disabled={!channelOn[c]}
                          checked={kindOn(k, c)}
                          onChange={(e) => setKind(k, c, e.currentTarget.checked)}
                        />
                      </DisabledReason>
                    </div>
                  </Table.Td>
                ))}
              </Table.Tr>
            ))}
          </Table.Tbody>
        </Table>
      </Card>

      <div className="grid gap-4 md:grid-cols-2">
        <Card id="notif-quiet" title={t("quiet.title")} intro={t("quiet.intro")}>
          <Switch
            color="accent"
            label={t("quiet.enable")}
            checked={quiet}
            onChange={(e) =>
              e.currentTarget.checked
                ? set({ quiet_start: 22 * 60, quiet_end: 7 * 60 })
                : set({ quiet_start: null, quiet_end: null })
            }
          />
          {quiet && (
            <>
              <div className="grid grid-cols-2 gap-3">
                <TimeField
                  size="xs"
                  label={t("quiet.from")}
                  value={toTime(s.quiet_start)}
                  onChange={(v) => set({ quiet_start: fromTime(v) ?? s.quiet_start })}
                />
                <TimeField
                  size="xs"
                  label={t("quiet.to")}
                  value={toTime(s.quiet_end)}
                  onChange={(v) => set({ quiet_end: fromTime(v) ?? s.quiet_end })}
                />
              </div>
              <Switch
                color="accent"
                label={t("quiet.urgent")}
                checked={s.quiet_allow_urgent}
                onChange={(e) => set({ quiet_allow_urgent: e.currentTarget.checked })}
              />
            </>
          )}
        </Card>
        <Card id="notif-digest" title={t("digest.title")} intro={t("digest.intro")}>
          <DisabledReason reason={s.email_enabled ? null : (noEmail ?? t("digest.needsEmail"))}>
            <Switch
              color="accent"
              label={t("digest.enable")}
              disabled={!s.email_enabled}
              checked={s.digest_enabled}
              onChange={(e) => set({ digest_enabled: e.currentTarget.checked })}
            />
          </DisabledReason>
          {s.digest_enabled && (
            <Select
              size="xs"
              label={t("digest.hour")}
              data={hours}
              value={String(s.digest_hour)}
              allowDeselect={false}
              onChange={(v) => v && set({ digest_hour: Number(v) })}
            />
          )}
        </Card>
      </div>

      <Card id="notif-reminders" title={t("reminders.title")} intro={t("reminders.intro")}>
        <Switch
          color="accent"
          label={t("reminders.enable")}
          checked={s.reminders ?? true}
          onChange={(e) => set({ reminders: e.currentTarget.checked })}
        />
        {(s.reminders ?? true) && (
          <>
            <div className="grid gap-3 sm:grid-cols-2">
              <Select
                size="xs"
                label={t("reminders.first")}
                data={FIRST_REMINDER.map((m) => ({ value: String(m), label: wait(m) }))}
                value={String(first)}
                allowDeselect={false}
                onChange={(v) => v && set({ reminder_first_min: Number(v) })}
              />
              <Select
                size="xs"
                label={t("reminders.count")}
                data={REMINDER_COUNTS.map((n) => ({
                  value: String(n),
                  label: t("reminders.times", { count: n }),
                }))}
                value={String(count)}
                allowDeselect={false}
                onChange={(v) => v && set({ reminder_count: Number(v) })}
              />
            </div>
            <p className="m-0 text-xs text-muted">
              {t("reminders.when", {
                list: format.list(
                  reminderTimes(first, count).map((m) => wait(m)),
                  { type: "conjunction" },
                ),
              })}
            </p>
          </>
        )}
      </Card>

      <Card id="notif-follow" title={t("follow.title")} intro={t("follow.intro")}>
        <Switch
          color="accent"
          label={t("follow.enable")}
          checked={s.follow ?? true}
          onChange={(e) => set({ follow: e.currentTarget.checked })}
        />
      </Card>

      <div>
        <DisabledReason reason={JSON.stringify(s) === JSON.stringify(initial) ? tc("nothingChanged") : null}>
          <Button
            loading={save.isPending}
            disabled={JSON.stringify(s) === JSON.stringify(initial)}
            onClick={() => save.mutate(s, { onSuccess: () => notify.saved(), onError: notify.error })}
          >
            {tc("save")}
          </Button>
        </DisabledReason>
      </div>
    </>
  );
}

/**
 * An administrator's way to the account email is sent from: its section, or its form right here in
 * the setup assistant, which shows one section at a time.
 */
function SetUpEmail() {
  const t = useTranslations("notificationSettings");
  const openSettings = useUi((s) => s.openSettings);
  const onboarding = useUi((s) => s.onboardingOpen);
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        size="compact-sm"
        variant="default"
        className="self-start"
        leftSection={<IconMailForward size={14} aria-hidden="true" />}
        onClick={() => (onboarding ? setOpen(true) : openSettings("outgoing"))}
      >
        {t("channels.emailSetUp")}
      </Button>
      <OutgoingForm opened={open} onClose={() => setOpen(false)} account={null} />
    </>
  );
}
