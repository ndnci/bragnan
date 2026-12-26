"use client";

import { Button, PasswordInput, Switch, TextInput } from "@mantine/core";
import { ApiError } from "@bragnan/sdk";
import {
  IconBrandGoogle,
  IconBrandWindows,
  IconCalendar,
  IconLink,
  IconServer,
  type Icon,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState, type ReactNode } from "react";
import { confirmAction } from "@/components/Confirm";
import { Notice } from "@/components/Notice";
import { useCan } from "@/lib/access";
import {
  goToSignIn,
  useCalendarAccounts,
  useCreateCalendarAccount,
  useDeleteCalendarAccount,
  useMe,
  useStartCalendarOAuth,
  useSyncCalendarAccount,
  useUpdateCalendar,
  useUpdateCalendarAccount,
  type CalendarAccount,
  type CalendarInfo,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useRelativeTime } from "@/lib/time";
import { BrandLogo, ServiceMark } from "../BrandLogo";
import { DisabledReason, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { colorOf } from "./calendar/layout";
import { OpenOption } from "./OptionsSettings";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";
import { Select } from "../Select";

type Provider = "google" | "microsoft";

/** CalDAV services people use most, to fill the address; every value stays editable. */
const presets = {
  icloud: "https://caldav.icloud.com",
  fastmail: "https://caldav.fastmail.com",
  nextcloud: "https://",
  other: "https://",
} as const;
type Preset = keyof typeof presets;
const presetIcons: Record<Preset, ReactNode> = {
  icloud: <BrandLogo brand="icloud" />,
  fastmail: <ServiceMark name="Fastmail" />,
  nextcloud: <BrandLogo brand="nextcloud" />,
  other: <IconServer size={18} stroke={1.6} aria-hidden="true" />,
};

const icons: Record<string, Icon> = {
  local: IconCalendar,
  google: IconBrandGoogle,
  microsoft: IconBrandWindows,
  caldav: IconServer,
  ics: IconLink,
};

/** My Bragnan → Calendars (ADR-0071): connected calendar accounts and which calendars are shown. */
export function CalendarSettings() {
  const t = useTranslations("calendars");
  const tc = useTranslations();
  const me = useMe();
  const { data, isLoading, error, refetch } = useCalendarAccounts();
  const start = useStartCalendarOAuth();
  const notify = useNotify();
  const [adding, setAdding] = useState<"caldav" | "ics" | null>(null);
  const [editing, setEditing] = useState<CalendarAccount | null>(null);
  const admin = useCan("connections");
  const providers = data?.providers;
  const notSetUp = (["google", "microsoft"] as const).filter((p) => providers && !providers[p]);
  const signIn = (provider: Provider, account_id?: string) =>
    start.mutate({ provider, account_id }, { onSuccess: (r) => goToSignIn(r.url), onError: notify.error });

  return (
    <div className="flex flex-col gap-4">
      <Card
        id="calendar-accounts"
        title={t("title")}
        intro={t("intro")}
        actions={
          <>
            {(["google", "microsoft"] as const).map((p) => (
              <DisabledReason key={p} reason={providers && !providers[p] ? t("notSetUp") : null}>
                <Button
                  size="xs"
                  variant="default"
                  leftSection={
                    p === "google" ? (
                      <IconBrandGoogle size={14} aria-hidden="true" />
                    ) : (
                      <IconBrandWindows size={14} aria-hidden="true" />
                    )
                  }
                  disabled={!providers?.[p]}
                  loading={start.isPending && start.variables?.provider === p && !start.variables.account_id}
                  onClick={() => signIn(p)}
                >
                  {t(`add.${p}`)}
                </Button>
              </DisabledReason>
            ))}
            <Button
              size="xs"
              variant="default"
              leftSection={<IconServer size={14} aria-hidden="true" />}
              onClick={() => setAdding("caldav")}
            >
              {t("add.caldav")}
            </Button>
            <Button
              size="xs"
              variant="default"
              leftSection={<IconLink size={14} aria-hidden="true" />}
              onClick={() => setAdding("ics")}
            >
              {t("add.ics")}
            </Button>
          </>
        }
      >
        {notSetUp.length > 0 && (
          <div
            className="flex flex-wrap items-center gap-3 rounded-xl border border-line p-3 text-xs text-muted"
            role="note"
          >
            <p className="m-0 min-w-0 flex-[1_1_240px]">{t(admin ? "adminSetUp" : "askAdmin")}</p>
            <OpenOption section="services" />
          </div>
        )}
        {isLoading ? (
          <ListSkeleton rows={2} />
        ) : error ? (
          <div className="flex items-center gap-3 text-sm">
            {errorMessage(error, tc)}
            <Button size="xs" variant="default" onClick={() => refetch()}>
              {tc("common.retry")}
            </Button>
          </div>
        ) : !data?.accounts.length ? (
          <Empty>{t("empty")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
            {data.accounts.map((a) => (
              <AccountRow
                key={a.id}
                account={a}
                calendars={data.calendars}
                canSignIn={
                  a.kind === "google" || a.kind === "microsoft" ? Boolean(providers?.[a.kind]) : false
                }
                signingIn={start.isPending && start.variables?.account_id === a.id}
                onSignIn={() => signIn(a.kind as Provider, a.id)}
                onEdit={() => setEditing(a)}
              />
            ))}
          </ul>
        )}
      </Card>
      <AddCalDav opened={adding === "caldav"} onClose={() => setAdding(null)} />
      <AddIcs opened={adding === "ics"} onClose={() => setAdding(null)} />
      {editing && <EditAccount key={editing.id} account={editing} onClose={() => setEditing(null)} />}
    </div>
  );
}

/** Words for an account's state: ok, or what went wrong at its last sync. */
function useStatus() {
  const t = useTranslations("calendars");
  return (status: string) => (t.has(`problems.${status}`) ? t(`problems.${status}`) : t("problems.other"));
}

function AccountRow({
  account: a,
  calendars,
  canSignIn,
  signingIn,
  onSignIn,
  onEdit,
}: {
  account: CalendarAccount;
  calendars: CalendarInfo[];
  canSignIn: boolean;
  signingIn: boolean;
  onSignIn: () => void;
  onEdit: () => void;
}) {
  const t = useTranslations("calendars");
  const ago = useRelativeTime();
  const notify = useNotify();
  const sync = useSyncCalendarAccount();
  const remove = useDeleteCalendarAccount();
  const update = useUpdateCalendar();
  const problem = useStatus();
  const Icon = icons[a.kind] ?? IconCalendar;
  const local = a.kind === "local";
  const ok = a.status === "ok";
  const own = calendars.filter((c) => c.account_id === a.id);
  const detail = local
    ? t("kinds.local")
    : [t(`kinds.${a.kind}`), a.oauth_account ?? a.username ?? a.url].filter(Boolean).join(" · ");
  return (
    <li className="flex flex-col gap-2 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="flex flex-wrap items-center gap-3">
        <Icon size={20} className="mt-0.5 self-start text-accent" aria-hidden="true" />
        {/* Wide enough for its name: on a phone, the badges and buttons go below. */}
        <div className="min-w-[10rem] flex-1">
          <b className="block truncate text-[13px] font-medium">{local ? t("own") : a.label}</b>
          <small className="block truncate text-[11px] text-muted">
            {detail}
            {!local && a.synced_at && ` · ${t("synced", { date: ago(a.synced_at) })}`}
          </small>
          {!local && !ok && <Notice className="mt-1.5">{problem(a.status)}</Notice>}
        </div>
        {!local && (
          <InfoBadge
            info={ok ? t("statusInfo.ok") : t("statusInfo.error")}
            variant="light"
            color={ok ? "accent" : "red"}
          >
            {ok ? t("status.ok") : t("status.error")}
          </InfoBadge>
        )}
        {a.kind === "ics" && (
          <InfoBadge info={t("readOnlyInfo")} variant="outline">
            {t("readOnly")}
          </InfoBadge>
        )}
        {!local && (
          <div className="flex flex-wrap gap-2">
            {(a.kind === "google" || a.kind === "microsoft") && a.status === "needs_sign_in" && (
              <DisabledReason reason={canSignIn ? null : t("notSetUp")}>
                <Button size="xs" loading={signingIn} disabled={!canSignIn} onClick={onSignIn}>
                  {t("signInAgain")}
                </Button>
              </DisabledReason>
            )}
            <Button
              size="xs"
              variant="default"
              loading={sync.isPending}
              onClick={() =>
                sync.mutate(a.id, {
                  onSuccess: (r) =>
                    r.status === "ok" ? notify.saved(t("syncedNow")) : notify.warn(problem(r.status)),
                  onError: notify.error,
                })
              }
            >
              {t("syncNow")}
            </Button>
            <Button size="xs" variant="default" onClick={onEdit}>
              {t("edit")}
            </Button>
            <Button
              size="xs"
              variant="subtle"
              color="red"
              loading={remove.isPending}
              onClick={async () => {
                if (
                  await confirmAction({
                    message: t("deleteConfirm", { name: a.label }),
                    confirmLabel: t("delete"),
                  })
                )
                  remove.mutate(a.id, { onError: notify.error });
              }}
            >
              {t("delete")}
            </Button>
          </div>
        )}
      </div>
      {own.length > 0 && (
        <ul
          className="m-0 flex list-none flex-col gap-1 border-t border-line p-0 pt-2"
          aria-label={t("calendarsOf", { name: local ? t("own") : a.label })}
        >
          {own.map((c) => (
            <li key={c.id} className="flex items-center gap-2 text-xs">
              <span
                aria-hidden="true"
                className="h-2.5 w-2.5 shrink-0 rounded-full"
                style={{ background: colorOf(calendars, c.id) }}
              />
              <span className="min-w-0 flex-1 truncate">{c.name}</span>
              {!c.writable && a.kind !== "ics" && (
                <InfoBadge info={t("readOnlyCalendarInfo")} variant="outline" size="xs">
                  {t("readOnly")}
                </InfoBadge>
              )}
              <Switch
                size="xs"
                label={t("shown")}
                checked={c.shown}
                onChange={(e) =>
                  update.mutate({ id: c.id, shown: e.currentTarget.checked }, { onError: notify.error })
                }
              />
            </li>
          ))}
        </ul>
      )}
    </li>
  );
}

/** Field errors of an account form, in this screen's words. */
function useAccountErrors(err: unknown) {
  const tc = useTranslations();
  const t = useTranslations("calendars");
  const errs = fieldErrors(err, tc);
  if (err instanceof ApiError) {
    for (const f of err.fields) {
      if (t.has(`problems.${f.code}`) && f.code !== "invalid" && f.code !== "required")
        errs[f.field] = t(`problems.${f.code}`);
    }
  }
  return errs;
}

function AddCalDav({ opened, onClose }: { opened: boolean; onClose: () => void }) {
  const t = useTranslations("calendars");
  return (
    <FormModal opened={opened} onClose={onClose} title={t("caldav.title")}>
      <CalDavForm onClose={onClose} />
    </FormModal>
  );
}

function CalDavForm({ onClose }: { onClose: () => void }) {
  const t = useTranslations("calendars");
  const notify = useNotify();
  const create = useCreateCalendarAccount();
  const errs = useAccountErrors(create.error);
  const [preset, setPreset] = useState<Preset>("icloud");
  const [label, setLabel] = useState("");
  const [url, setUrl] = useState<string>(presets.icloud);
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const missing = !url.trim() || url.trim() === "https://" || !username.trim() || !password;
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        create.mutate(
          { kind: "caldav", label, url: url.trim(), username: username.trim(), password },
          {
            onSuccess: () => {
              notify.saved(t("added"));
              onClose();
            },
            onError: (err) => {
              if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
            },
          },
        );
      }}
    >
      <Select
        label={t("caldav.service")}
        value={preset}
        allowDeselect={false}
        data={(Object.keys(presets) as Preset[]).map((p) => ({
          value: p,
          label: t(`caldav.presets.${p}`),
          icon: presetIcons[p],
        }))}
        onChange={(p) => {
          const next = (p ?? "other") as Preset;
          setPreset(next);
          setUrl(presets[next]);
        }}
      />
      <p className="m-0 text-xs text-muted" role="note">
        {t(`caldav.help.${preset}`)}
      </p>
      <TextInput
        label={t("caldav.url")}
        description={preset === "nextcloud" ? t("caldav.nextcloudUrl") : t("caldav.urlHint")}
        required
        type="url"
        value={url}
        error={errs.url}
        onChange={(e) => setUrl(e.currentTarget.value)}
      />
      <TextInput
        label={t("caldav.username")}
        description={preset === "icloud" ? t("caldav.icloudUser") : undefined}
        required
        autoComplete="username"
        value={username}
        error={errs.username}
        onChange={(e) => setUsername(e.currentTarget.value)}
      />
      <PasswordInput
        label={t("caldav.password")}
        description={t("caldav.passwordHint")}
        required
        autoComplete="new-password"
        value={password}
        error={errs.password}
        onChange={(e) => setPassword(e.currentTarget.value)}
      />
      <TextInput
        label={t("label")}
        description={t("labelHint")}
        maxLength={80}
        value={label}
        error={errs.label}
        onChange={(e) => setLabel(e.currentTarget.value)}
      />
      <FormActions onCancel={onClose}>
        <SubmitButton loading={create.isPending} disabled={missing}>
          {t("checkAndAdd")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function AddIcs({ opened, onClose }: { opened: boolean; onClose: () => void }) {
  const t = useTranslations("calendars");
  return (
    <FormModal opened={opened} onClose={onClose} title={t("ics.title")}>
      <IcsForm onClose={onClose} />
    </FormModal>
  );
}

function IcsForm({ onClose }: { onClose: () => void }) {
  const t = useTranslations("calendars");
  const notify = useNotify();
  const create = useCreateCalendarAccount();
  const errs = useAccountErrors(create.error);
  const [label, setLabel] = useState("");
  const [url, setUrl] = useState("");
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        create.mutate(
          { kind: "ics", label, url: url.trim() },
          {
            onSuccess: () => {
              notify.saved(t("added"));
              onClose();
            },
            onError: (err) => {
              if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
            },
          },
        );
      }}
    >
      <p className="m-0 text-xs text-muted" role="note">
        {t("ics.intro")}
      </p>
      <TextInput
        label={t("ics.url")}
        description={t("ics.urlHint")}
        required
        value={url}
        error={errs.url}
        onChange={(e) => setUrl(e.currentTarget.value)}
      />
      <TextInput
        label={t("label")}
        description={t("ics.labelHint")}
        maxLength={80}
        value={label}
        error={errs.label}
        onChange={(e) => setLabel(e.currentTarget.value)}
      />
      <FormActions onCancel={onClose}>
        <SubmitButton loading={create.isPending} disabled={!url.trim()}>
          {t("checkAndAdd")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function EditAccount({ account: a, onClose }: { account: CalendarAccount; onClose: () => void }) {
  const t = useTranslations("calendars");
  const tc = useTranslations("common");
  const notify = useNotify();
  const update = useUpdateCalendarAccount();
  const errs = useAccountErrors(update.error);
  const [label, setLabel] = useState(a.label);
  const [password, setPassword] = useState("");
  const changed = label.trim() !== a.label || password !== "";
  return (
    <FormModal opened onClose={onClose} title={t("editTitle", { name: a.label })}>
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          update.mutate(
            { id: a.id, label: label.trim(), password: password || undefined },
            {
              onSuccess: () => {
                notify.saved();
                onClose();
              },
              onError: (err) => {
                if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
              },
            },
          );
        }}
      >
        <TextInput
          label={t("label")}
          required
          maxLength={80}
          value={label}
          error={errs.label}
          onChange={(e) => setLabel(e.currentTarget.value)}
        />
        {a.kind === "caldav" && (
          <PasswordInput
            label={t("newPassword")}
            description={t("newPasswordHint")}
            autoComplete="new-password"
            value={password}
            error={errs.password}
            onChange={(e) => setPassword(e.currentTarget.value)}
          />
        )}
        <FormActions onCancel={onClose}>
          <SubmitButton
            loading={update.isPending}
            disabled={!changed || !label.trim()}
            reason={!label.trim() ? undefined : tc("nothingChanged")}
          >
            {tc("save")}
          </SubmitButton>
        </FormActions>
      </form>
    </FormModal>
  );
}
