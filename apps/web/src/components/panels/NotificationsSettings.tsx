"use client";

import { Alert, Button, Select, Switch, Table, TextInput } from "@mantine/core";
import { IconBell, IconBellOff, IconDeviceDesktop, IconSend, IconTrash } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useState } from "react";
import { DisabledReason } from "@/components/Explain";
import {
  useAddPushDevice,
  useDeletePushDevice,
  useForgetPushDevice,
  useNotificationSettings,
  usePushDevices,
  useSaveNotificationSettings,
  useSendTestNotification,
  type NotificationSettings,
} from "@/lib/api";
import { currentSubscription, pushSupport, subscribe, unsubscribe, type PushSupport } from "@/lib/push";
import { useRelativeTime } from "@/lib/time";
import { Card, Empty, PanelSkeleton, useNotify } from "./ui";

/** The kinds people can tune per channel, in the order shown. */
const KINDS = ["task.assigned", "task.reminder", "person.birthday", "person.birthday_soon"] as const;

const toTime = (m: number | null | undefined) =>
  m == null ? "" : `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
const fromTime = (s: string): number | null => {
  const m = /^(\d{2}):(\d{2})$/.exec(s);
  return m ? Number(m[1]) * 60 + Number(m[2]) : null;
};

/** Your account → Notifications (T-003): this browser, devices, channels per kind, quiet hours, digest. */
export function NotificationsSettings() {
  const view = useNotificationSettings();
  if (!view.data) return <PanelSkeleton />;
  return (
    <div className="flex flex-col gap-4">
      <ThisBrowser publicKey={view.data.push_public_key} />
      <ChannelsForm
        key={JSON.stringify(view.data.settings)}
        initial={view.data.settings}
        emailAvailable={view.data.available.email}
        chatAvailable={view.data.available.chat}
      />
    </div>
  );
}

function ThisBrowser({ publicKey }: { publicKey: string }) {
  const t = useTranslations("notificationSettings");
  const ago = useRelativeTime();
  const notify = useNotify();
  const devices = usePushDevices();
  const add = useAddPushDevice();
  const remove = useDeletePushDevice();
  const forget = useForgetPushDevice();
  const test = useSendTestNotification();
  const [support, setSupport] = useState<PushSupport>("unsupported");
  const [endpoint, setEndpoint] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // Browser capabilities are only known after mounting.
  useEffect(() => {
    let alive = true;
    void currentSubscription().then((s) => {
      if (!alive) return;
      setSupport(pushSupport());
      setEndpoint(s?.endpoint ?? null);
    });
    return () => {
      alive = false;
    };
  }, []);

  const service = endpoint ? new URL(endpoint).host : null;
  const registered = !!service && (devices.data ?? []).some((d) => d.service === service);
  const on = support === "granted" && !!endpoint && registered;

  const turnOn = async () => {
    setBusy(true);
    try {
      const keys = await subscribe(publicKey);
      await add.mutateAsync(keys);
      setEndpoint(keys.endpoint);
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
      setEndpoint(null);
    } catch (e) {
      notify.error(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card
      id="notif-browser"
      title={t("browser.title")}
      intro={t("browser.intro")}
      actions={
        <Button
          size="compact-sm"
          variant="default"
          leftSection={<IconSend size={14} aria-hidden="true" />}
          loading={test.isPending}
          onClick={() =>
            test.mutate(undefined, { onSuccess: () => notify.saved(t("testSent")), onError: notify.error })
          }
        >
          {t("test")}
        </Button>
      }
    >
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
                <IconDeviceDesktop size={18} className="text-accent" aria-hidden="true" />
                <div className="min-w-0 flex-1">
                  <b className="block truncate text-[13px] font-medium">{d.label ?? d.service}</b>
                  <small className="block text-[11px] text-muted">
                    {d.service} ·{" "}
                    {d.last_success_at
                      ? t("devices.lastDelivery", { date: ago(d.last_success_at) })
                      : t("devices.never")}
                  </small>
                </div>
                <Button
                  size="compact-sm"
                  variant="subtle"
                  color="red"
                  aria-label={t("devices.remove", { name: d.label ?? d.service })}
                  loading={remove.isPending && remove.variables === d.id}
                  onClick={() => remove.mutate(d.id, { onError: notify.error })}
                >
                  <IconTrash size={14} aria-hidden="true" />
                </Button>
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
  emailAvailable,
  chatAvailable,
}: {
  initial: NotificationSettings;
  emailAvailable: boolean;
  chatAvailable: boolean;
}) {
  const t = useTranslations("notificationSettings");
  const tc = useTranslations("common");
  const tk = useTranslations("inbox.kinds");
  const notify = useNotify();
  const save = useSaveNotificationSettings();
  const [s, setS] = useState<NotificationSettings>(initial);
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
      <Card id="notif-channels" title={t("channels.title")} intro={t("channels.intro")}>
        <div className="flex flex-col gap-3">
          <Switch
            color="accent"
            label={t("channels.push")}
            checked={s.push_enabled}
            onChange={(e) => set({ push_enabled: e.currentTarget.checked })}
          />
          <DisabledReason
            reason={!emailAvailable && !s.email_enabled ? t("channels.emailUnavailable") : null}
          >
            <Switch
              color="accent"
              label={t("channels.email")}
              description={emailAvailable ? undefined : t("channels.emailUnavailable")}
              disabled={!emailAvailable && !s.email_enabled}
              checked={s.email_enabled}
              onChange={(e) => set({ email_enabled: e.currentTarget.checked })}
            />
          </DisabledReason>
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
            {KINDS.map((k) => (
              <Table.Tr key={k}>
                <Table.Td>{tk(k)}</Table.Td>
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
                          aria-label={`${tk(k)} · ${t(`channels.${c}Short`)}`}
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
                <TextInput
                  type="time"
                  size="xs"
                  label={t("quiet.from")}
                  value={toTime(s.quiet_start)}
                  onChange={(e) => set({ quiet_start: fromTime(e.currentTarget.value) ?? s.quiet_start })}
                />
                <TextInput
                  type="time"
                  size="xs"
                  label={t("quiet.to")}
                  value={toTime(s.quiet_end)}
                  onChange={(e) => set({ quiet_end: fromTime(e.currentTarget.value) ?? s.quiet_end })}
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
          <DisabledReason
            reason={
              s.email_enabled
                ? null
                : emailAvailable
                  ? t("digest.needsEmail")
                  : t("channels.emailUnavailable")
            }
          >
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
