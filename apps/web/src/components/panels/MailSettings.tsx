"use client";

import { Button, NumberInput, PasswordInput, Switch, TagsInput, TextInput } from "@mantine/core";
import { IconBrandGoogle, IconBrandWindows, IconMail } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { Notice } from "@/components/Notice";
import {
  goToSignIn,
  useCreateMailAccount,
  useDeleteMailAccount,
  useMailAccounts,
  useMailCommands,
  useOAuthProviders,
  useStartMailOAuth,
  useTestMailAccount,
  useUpdateMailAccount,
  type MailAccount,
  type MailAccountInput,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useMailErrors, useServerError } from "@/lib/mailServers";
import { useRelativeTime } from "@/lib/time";
import { findProvider, providerOfAccount } from "@/lib/mailProviders";
import { DisabledReason, InfoBadge, Explained } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { ProviderAdvice, ProviderLogo, ProviderSelect, useOAuthOff } from "./MailProviders";
import { OpenOption } from "./OptionsSettings";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";
import { Select } from "../Select";

export function MailSettings() {
  const t = useTranslations("mail");
  const { data, isLoading, error, refetch } = useMailAccounts();
  const tc = useTranslations();
  const [adding, setAdding] = useState(false);
  const [editing, setEditing] = useState<MailAccount | null>(null);
  return (
    <div className="flex flex-col gap-4">
      <Card
        id="mail-accounts"
        title={t("title")}
        intro={t("intro")}
        actions={
          <Button size="xs" leftSection={<IconMail size={14} />} onClick={() => setAdding(true)}>
            {t("add")}
          </Button>
        }
      >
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
            {data.map((a) => (
              <AccountRow key={a.id} account={a} onEdit={() => setEditing(a)} />
            ))}
          </ul>
        )}
      </Card>
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("add")}>
        <AddAccount onClose={() => setAdding(false)} />
      </FormModal>
      {editing && (
        <EditAccount
          key={editing.id}
          account={data?.find((a) => a.id === editing.id) ?? editing}
          onClose={() => setEditing(null)}
        />
      )}
    </div>
  );
}

function AccountRow({ account: a, onEdit }: { account: MailAccount; onEdit: () => void }) {
  const tips = useTranslations("tips");
  const t = useTranslations("mail");
  const ago = useRelativeTime();
  const notify = useNotify();
  const test = useTestMailAccount();
  const remove = useDeleteMailAccount();
  const serverError = useServerError();
  const providers = useOAuthProviders();
  const start = useStartMailOAuth();
  const ok = a.status === "ok";
  const provider =
    a.oauth_provider === "google" || a.oauth_provider === "microsoft" ? a.oauth_provider : null;
  const needsSignIn = a.status === "needs_sign_in";
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <ProviderLogo provider={providerOfAccount(a)} />
      <div className="words">
        <b className="block truncate text-[13px] font-medium">{a.label}</b>
        <small className="block truncate text-[11px] text-muted">
          {a.address}
          {a.checked_at && ` · ${t("checked", { date: ago(a.checked_at) })}`}
        </small>
        {!ok && (
          <Notice className="mt-1.5">
            {needsSignIn
              ? t("status.needsSignIn")
              : a.status === "unknown"
                ? t("status.unknown")
                : (serverError(a.status) ?? t("status.failed"))}
          </Notice>
        )}
      </div>
      <InfoBadge
        info={t(`statusInfo.${ok ? "ok" : a.status === "unknown" ? "unchecked" : "error"}`)}
        variant="light"
        color={ok ? "accent" : a.status === "unknown" ? "gray" : "red"}
      >
        {ok ? t("status.ok") : a.status === "unknown" ? t("status.unchecked") : t("status.error")}
      </InfoBadge>
      {provider && (
        <InfoBadge info={t("oauth.viaInfo")} variant="outline">
          {t(`oauth.via.${provider}`)}
        </InfoBadge>
      )}
      {a.commands_enabled && (
        <InfoBadge info={t("commands.onInfo")} variant="outline">
          {t("commands.on")}
        </InfoBadge>
      )}
      <div className="flex gap-2">
        {provider && providers.data?.[provider] && (needsSignIn || a.status !== "ok") && (
          <Button
            size="xs"
            loading={start.isPending}
            onClick={() =>
              start.mutate(
                { provider, account_id: a.id },
                { onSuccess: (r) => goToSignIn(r.url), onError: notify.error },
              )
            }
          >
            {t("oauth.again")}
          </Button>
        )}
        <Explained info={tips("mailTest")}>
          <Button
            size="xs"
            variant="default"
            loading={test.isPending}
            onClick={() =>
              test.mutate(a.id, {
                onSuccess: (r) =>
                  r.status === "ok"
                    ? notify.saved(t("testOk"))
                    : notify.warn(serverError(r.status) ?? t("status.failed")),
                onError: notify.error,
              })
            }
          >
            {t("test")}
          </Button>
        </Explained>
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
                message: t("deleteConfirm", { address: a.address }),
                confirmLabel: t("delete"),
              })
            ) {
              remove.mutate(a.id, { onError: notify.error });
            }
          }}
        >
          {t("delete")}
        </Button>
      </div>
    </li>
  );
}

const blank: MailAccountInput = {
  label: "",
  address: "",
  display_name: "",
  username: "",
  password: "",
  imap_host: "",
  imap_port: 993,
  imap_security: "tls",
  smtp_host: "",
  smtp_port: 465,
  smtp_security: "tls",
};

/** The form starts on the provider list; the servers come from the chosen provider. */
function AddAccount({ onClose }: { onClose: () => void }) {
  const t = useTranslations("mail");
  const create = useCreateMailAccount();
  const notify = useNotify();
  const start = useStartMailOAuth();
  const oauthOff = useOAuthOff();
  const [form, setForm] = useState<MailAccountInput>(blank);
  // No provider yet: the list opens at its top, and the form is the one for another server.
  const [preset, setPreset] = useState("");
  const [editServers, setEditServers] = useState(false);
  const errs = useMailErrors(create.error);
  const provider = findProvider(preset);
  const set = <K extends keyof MailAccountInput>(k: K, v: MailAccountInput[K]) =>
    setForm((f) => ({ ...f, [k]: v }));
  const security = (["tls", "starttls", "none"] as const).map((v) => ({
    value: v,
    label: t(`security.${v}`),
  }));
  const choose = (id: string) => {
    const p = findProvider(id);
    setPreset(id);
    setEditServers(false);
    create.reset();
    if (p?.kind === "password")
      setForm((f) => ({
        ...f,
        imap_host: p.imap.host,
        imap_port: p.imap.port,
        imap_security: p.imap.security,
        smtp_host: p.smtp.host,
        smtp_port: p.smtp.port,
        smtp_security: p.smtp.security,
      }));
    // Bridge shows its own servers: they are copied from it, only its default ports are known.
    if (p?.kind === "bridge")
      setForm((f) => ({
        ...f,
        imap_host: "",
        imap_port: p.ports.imap,
        smtp_host: "",
        smtp_port: p.ports.smtp,
      }));
  };
  const signIn = (p: "google" | "microsoft") =>
    start.mutate(
      { provider: p, label: form.label ?? "" },
      { onSuccess: (r) => goToSignIn(r.url), onError: notify.error },
    );
  const oauth = provider?.kind === "oauth" || provider?.kind === "password" ? provider.oauth : undefined;
  const serverError = Boolean(
    errs.imap || errs.smtp || errs.imap_host || errs.smtp_host || errs.imap_security || errs.smtp_security,
  );
  const showServers = provider?.kind !== "password" || editServers || serverError;
  const label = (
    <TextInput
      label={t("label")}
      description={t("labelHint")}
      value={form.label ?? ""}
      error={errs.label}
      onChange={(e) => set("label", e.currentTarget.value)}
    />
  );

  if (provider?.kind === "oauth") {
    const off = oauthOff(provider.oauth);
    return (
      <div className="flex flex-col gap-3">
        <ProviderSelect value={preset} onChange={choose} />
        <ProviderAdvice provider={provider} />
        {label}
        <FormActions onCancel={onClose}>
          <DisabledReason reason={off}>
            <Button disabled={off !== null} loading={start.isPending} onClick={() => signIn(provider.oauth)}>
              {t(`oauth.with.${provider.oauth}`)}
            </Button>
          </DisabledReason>
        </FormActions>
      </div>
    );
  }

  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        create.mutate(
          { ...form, username: form.username.trim() || form.address.trim() },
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
      <ProviderSelect value={preset} onChange={choose} />
      {oauth && (
        <section className="flex flex-col gap-2" aria-labelledby="mail-oauth">
          <h4 id="mail-oauth" className="m-0 text-[13px] font-semibold">
            {t("oauth.title")}
          </h4>
          <p className="m-0 text-xs text-muted">{t("oauth.intro")}</p>
          <DisabledReason reason={oauthOff(oauth)} className="inline-flex self-start">
            <Button
              variant="default"
              leftSection={
                oauth === "google" ? (
                  <IconBrandGoogle size={16} aria-hidden="true" />
                ) : (
                  <IconBrandWindows size={16} aria-hidden="true" />
                )
              }
              disabled={oauthOff(oauth) !== null}
              loading={start.isPending}
              onClick={() => signIn(oauth)}
            >
              {t(`oauth.with.${oauth}`)}
            </Button>
          </DisabledReason>
          {oauthOff(oauth) !== null && <OpenOption section="services" />}
          <p className="m-0 text-xs text-muted">{t("oauth.orPassword")}</p>
        </section>
      )}
      {provider && <ProviderAdvice provider={provider} />}
      <div className="grid gap-3 sm:grid-cols-2">
        <TextInput
          label={t("address")}
          type="email"
          required
          value={form.address}
          error={errs.address}
          onChange={(e) => set("address", e.currentTarget.value)}
        />
        <TextInput
          label={t("displayName")}
          value={form.display_name ?? ""}
          error={errs.display_name}
          onChange={(e) => set("display_name", e.currentTarget.value)}
        />
        <TextInput
          label={t("username")}
          description={t("usernameHint")}
          value={form.username}
          error={errs.username}
          onChange={(e) => set("username", e.currentTarget.value)}
        />
        <PasswordInput
          label={t("password")}
          required
          autoComplete="new-password"
          value={form.password}
          error={errs.password}
          onChange={(e) => set("password", e.currentTarget.value)}
        />
      </div>
      {showServers ? (
        <>
          <fieldset className="m-0 grid gap-3 border-0 p-0 sm:grid-cols-[1fr_110px_150px]">
            <legend className="mb-1 text-[13px] font-medium">{t("incoming")}</legend>
            <TextInput
              label={t("host")}
              required
              value={form.imap_host}
              error={errs.imap ?? errs.imap_host}
              onChange={(e) => set("imap_host", e.currentTarget.value)}
            />
            <NumberInput
              label={t("port")}
              min={1}
              max={65535}
              required
              value={form.imap_port}
              onChange={(v) => set("imap_port", Number(v) || 0)}
            />
            <Select
              label={t("securityLabel")}
              data={security}
              allowDeselect={false}
              value={form.imap_security}
              error={errs.imap_security}
              onChange={(v) => v && set("imap_security", v)}
            />
          </fieldset>
          <fieldset className="m-0 grid gap-3 border-0 p-0 sm:grid-cols-[1fr_110px_150px]">
            <legend className="mb-1 text-[13px] font-medium">{t("outgoing")}</legend>
            <TextInput
              label={t("host")}
              required
              value={form.smtp_host}
              error={errs.smtp ?? errs.smtp_host}
              onChange={(e) => set("smtp_host", e.currentTarget.value)}
            />
            <NumberInput
              label={t("port")}
              min={1}
              max={65535}
              required
              value={form.smtp_port}
              onChange={(v) => set("smtp_port", Number(v) || 0)}
            />
            <Select
              label={t("securityLabel")}
              data={security}
              allowDeselect={false}
              value={form.smtp_security}
              error={errs.smtp_security}
              onChange={(v) => v && set("smtp_security", v)}
            />
          </fieldset>
        </>
      ) : (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-xl border border-line px-3 py-2 text-xs">
          <dl className="m-0 grid words gap-x-3 gap-y-0.5 sm:grid-cols-[auto_1fr]">
            <dt className="text-muted">{t("incoming")}</dt>
            <dd className="m-0 truncate">
              {form.imap_host}:{form.imap_port} ·{" "}
              {security.find((o) => o.value === form.imap_security)?.label}
            </dd>
            <dt className="text-muted">{t("outgoing")}</dt>
            <dd className="m-0 truncate">
              {form.smtp_host}:{form.smtp_port} ·{" "}
              {security.find((o) => o.value === form.smtp_security)?.label}
            </dd>
          </dl>
          <Button size="compact-xs" variant="default" onClick={() => setEditServers(true)}>
            {t("editServers")}
          </Button>
        </div>
      )}
      {create.error instanceof ApiError && create.error.fields.some((f) => f.code === "tls_required") && (
        <OpenOption section="network" allow />
      )}
      {label}
      <FormActions onCancel={onClose}>
        <Button type="submit" loading={create.isPending}>
          {t("checkAndAdd")}
        </Button>
      </FormActions>
    </form>
  );
}

function EditAccount({ account: a, onClose }: { account: MailAccount; onClose: () => void }) {
  const t = useTranslations("mail");
  const tc = useTranslations("common");
  const ago = useRelativeTime();
  const update = useUpdateMailAccount();
  const notify = useNotify();
  const commands = useMailCommands(a.id);
  const errs = useMailErrors(update.error);
  const [label, setLabel] = useState(a.label);
  const [displayName, setDisplayName] = useState(a.display_name ?? "");
  const [password, setPassword] = useState("");
  const [enabled, setEnabled] = useState(a.commands_enabled);
  const [senders, setSenders] = useState<string[]>(a.command_senders);
  const [authserv, setAuthserv] = useState(a.authserv_id ?? "");
  return (
    <FormModal opened onClose={onClose} title={a.address}>
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          update.mutate(
            {
              id: a.id,
              body: {
                label,
                display_name: displayName,
                password: password || null,
                commands_enabled: enabled,
                command_senders: senders,
                authserv_id: authserv,
              },
            },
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
        <div className="grid gap-3 sm:grid-cols-2">
          <TextInput
            label={t("label")}
            value={label}
            error={errs.label}
            onChange={(e) => setLabel(e.currentTarget.value)}
          />
          <TextInput
            label={t("displayName")}
            value={displayName}
            error={errs.display_name}
            onChange={(e) => setDisplayName(e.currentTarget.value)}
          />
        </div>
        {a.auth === "oauth" ? (
          <p className="m-0 text-xs text-muted">{t("oauth.noPassword")}</p>
        ) : (
          <PasswordInput
            label={t("newPassword")}
            description={t("newPasswordHint")}
            autoComplete="new-password"
            value={password}
            error={errs.password ?? errs.imap ?? errs.smtp}
            onChange={(e) => setPassword(e.currentTarget.value)}
          />
        )}
        <section
          className="flex flex-col gap-3 rounded-xl border border-line p-3"
          aria-labelledby="mail-commands"
        >
          <h4 id="mail-commands" className="m-0 text-[13px] font-semibold">
            {t("commands.title")}
          </h4>
          <p className="m-0 text-xs text-muted">{t("commands.help")}</p>
          <Switch
            label={t("commands.enable")}
            checked={enabled}
            onChange={(e) => setEnabled(e.currentTarget.checked)}
          />
          <TagsInput
            label={t("commands.senders")}
            description={t("commands.sendersHint")}
            value={senders}
            maxTags={10}
            error={errs.command_senders}
            onChange={setSenders}
          />
          <TextInput
            label={t("commands.authserv")}
            description={t("commands.authservHint")}
            placeholder="mx.example.org"
            value={authserv}
            error={errs.authserv_id}
            onChange={(e) => setAuthserv(e.currentTarget.value)}
          />
          {commands.data && commands.data.length > 0 && (
            <ul className="m-0 flex list-none flex-col gap-1 p-0" aria-label={t("commands.recent")}>
              {commands.data.map((c) => (
                <li key={c.id} className="flex items-center gap-2 text-xs">
                  <InfoBadge
                    info={t(`commands.${c.status === "accepted" ? "acceptedInfo" : "refusedInfo"}`)}
                    size="xs"
                    variant="light"
                    color={c.status === "accepted" ? "accent" : "red"}
                  >
                    {t(`commands.${c.status === "accepted" ? "accepted" : "refused"}`)}
                  </InfoBadge>
                  <span className="min-w-0 flex-1 truncate">
                    {c.sender} · {c.subject || "—"}
                    {c.reason && ` · ${t(`commands.reasons.${c.reason}`)}`}
                  </span>
                  <small className="text-muted">{ago(c.received_at)}</small>
                </li>
              ))}
            </ul>
          )}
        </section>
        <FormActions onCancel={onClose}>
          <Button type="submit" loading={update.isPending}>
            {tc("save")}
          </Button>
        </FormActions>
      </form>
    </FormModal>
  );
}
