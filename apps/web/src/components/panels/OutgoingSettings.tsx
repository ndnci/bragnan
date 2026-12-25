"use client";

import { Button, NumberInput, PasswordInput, TextInput } from "@mantine/core";
import { IconMailForward, IconSend } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { findProvider } from "@/lib/mailProviders";
import {
  useOutgoingEmail,
  useRemoveOutgoingEmail,
  useSaveOutgoingEmail,
  useTestOutgoingEmail,
  type OutgoingEmailAccount,
} from "@/lib/api";
import { mailServers, useMailErrors, useServerError, type MailSecurity } from "@/lib/mailServers";
import { ProviderLogo } from "./MailProviders";
import { InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { Card, Empty, PanelSkeleton, useNotify } from "./ui";
import { Select } from "../Select";

/** Administration → Outgoing email (ADR-0061): the account this server sends its own messages from. */
export function OutgoingSettings() {
  const t = useTranslations("outgoing");
  const outgoing = useOutgoingEmail();
  const [editing, setEditing] = useState(false);
  if (!outgoing.data) return <PanelSkeleton rows={1} />;
  const account = outgoing.data.account;
  return (
    <>
      <Card
        id="outgoing-title"
        title={t("title")}
        intro={t("intro")}
        actions={
          !account && (
            <Button
              size="xs"
              leftSection={<IconMailForward size={14} aria-hidden="true" />}
              onClick={() => setEditing(true)}
            >
              {t("setUp")}
            </Button>
          )
        }
      >
        {account ? (
          <Account account={account} onEdit={() => setEditing(true)} />
        ) : (
          <Empty>{t("empty")}</Empty>
        )}
      </Card>
      <OutgoingForm opened={editing} onClose={() => setEditing(false)} account={account ?? null} />
    </>
  );
}

function Account({ account: a, onEdit }: { account: OutgoingEmailAccount; onEdit: () => void }) {
  const t = useTranslations("outgoing");
  const notify = useNotify();
  const serverError = useServerError();
  const test = useTestOutgoingEmail();
  const remove = useRemoveOutgoingEmail();
  const fixed = a.source === "environment";
  const result = test.data;
  const why = (code: string) =>
    code === "rejected" ? t("rejected") : (serverError(code) ?? serverError("protocol")!);
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
        <IconMailForward size={20} className="mt-0.5 self-start text-accent" aria-hidden="true" />
        <div className="min-w-0 flex-[1_1_180px]">
          <b className="block truncate text-[13px] font-medium">
            {a.from_name ? `${a.from_name} · ${a.from_address}` : a.from_address}
          </b>
          <small className="block truncate text-[11px] text-muted">
            {a.host}:{a.port}
          </small>
        </div>
        {fixed && (
          <InfoBadge info={t("environmentInfo")} variant="light">
            {t("environment")}
          </InfoBadge>
        )}
        <div className="flex flex-wrap gap-2">
          <Button
            size="xs"
            variant="default"
            leftSection={<IconSend size={14} aria-hidden="true" />}
            loading={test.isPending}
            onClick={() => test.mutate(undefined, { onError: notify.error })}
          >
            {t("test")}
          </Button>
          {!fixed && (
            <>
              <Button size="xs" variant="default" onClick={onEdit}>
                {t("edit")}
              </Button>
              <Button
                size="xs"
                variant="subtle"
                color="red"
                loading={remove.isPending}
                onClick={async () => {
                  if (await confirmAction({ message: t("removeConfirm"), confirmLabel: t("remove") }))
                    remove.mutate(undefined, { onError: notify.error });
                }}
              >
                {t("remove")}
              </Button>
            </>
          )}
        </div>
      </div>
      {result && !test.isPending && (
        <p role="status" className={`m-0 text-[13px] ${result.sent ? "text-ok" : "text-danger"}`}>
          {result.sent
            ? t("sent", { address: result.address })
            : t("notSent", { reason: why(result.reason ?? "") })}
        </p>
      )}
    </div>
  );
}

/** Sets up or changes the account; the server is checked before anything is saved. */
export function OutgoingForm({
  opened,
  onClose,
  account,
}: {
  opened: boolean;
  onClose: () => void;
  account: OutgoingEmailAccount | null;
}) {
  const t = useTranslations("outgoing");
  return (
    <FormModal opened={opened} onClose={onClose} title={t("title")}>
      <Fields account={account} onClose={onClose} />
    </FormModal>
  );
}

function Fields({ account, onClose }: { account: OutgoingEmailAccount | null; onClose: () => void }) {
  const t = useTranslations("outgoing");
  const tm = useTranslations("mail");
  const tc = useTranslations("common");
  const save = useSaveOutgoingEmail();
  const notify = useNotify();
  const errs = useMailErrors(save.error);
  const known = Object.keys(mailServers).find((k) => mailServers[k]!.smtp[0] === account?.host);
  const [preset, setPreset] = useState(known ?? "other");
  const [server, setServer] = useState({
    host: account?.host ?? "",
    port: account?.port ?? 587,
    security: (account?.security ?? "starttls") as MailSecurity,
  });
  const [address, setAddress] = useState(account?.from_address ?? "");
  const [name, setName] = useState(account?.from_name ?? "Bragnan");
  // Follows the sender address until someone types another one.
  const [typedUser, setTypedUser] = useState<string | null>(account ? (account.username ?? "") : null);
  const [password, setPassword] = useState("");
  const username = typedUser ?? address;
  // Changing the server by hand leaves the provider it came from.
  const edit = (next: Partial<typeof server>) => {
    setServer({ ...server, ...next });
    setPreset("other");
  };
  const keeps =
    !!account?.username && account.username === username.trim() && account.host === server.host.trim();
  const missing = !server.host.trim() || !address.trim() || (!!username.trim() && !password && !keeps);
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate(
          {
            ...server,
            host: server.host.trim(),
            username: username.trim() || null,
            password: password || null,
            from_address: address.trim(),
            from_name: name.trim() || null,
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
      <Select
        label={tm("provider")}
        value={preset}
        allowDeselect={false}
        data={[
          ...Object.entries(mailServers).map(([value, { label }]) => ({
            value,
            label,
            icon: <ProviderLogo provider={findProvider(value) ?? { name: label, logo: value }} />,
          })),
          { value: "other", label: tm("otherProvider"), icon: <ProviderLogo /> },
        ]}
        onChange={(v) => {
          setPreset(v ?? "other");
          const smtp = v ? mailServers[v]?.smtp : undefined;
          if (smtp) setServer({ host: smtp[0], port: smtp[1], security: smtp[2] });
        }}
      />
      <div className="grid gap-3 sm:grid-cols-2">
        <TextInput
          label={t("fromAddress")}
          type="email"
          required
          value={address}
          error={errs.from_address}
          onChange={(e) => setAddress(e.currentTarget.value)}
        />
        <TextInput
          label={t("fromName")}
          value={name}
          error={errs.from_name}
          onChange={(e) => setName(e.currentTarget.value)}
        />
      </div>
      <div className="grid gap-3 sm:grid-cols-[1fr_100px_190px]">
        <TextInput
          label={tm("host")}
          required
          value={server.host}
          error={errs.host}
          onChange={(e) => edit({ host: e.currentTarget.value })}
        />
        <NumberInput
          label={tm("port")}
          min={1}
          max={65535}
          required
          value={server.port}
          onChange={(v) => edit({ port: Number(v) || 0 })}
        />
        <Select
          label={tm("securityLabel")}
          data={(["tls", "starttls", "none"] as const).map((v) => ({ value: v, label: tm(`security.${v}`) }))}
          allowDeselect={false}
          value={server.security}
          error={errs.security}
          onChange={(v) => v && edit({ security: v as MailSecurity })}
        />
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <TextInput
          label={tm("username")}
          description={t("usernameHint")}
          value={username}
          error={errs.username}
          onChange={(e) => setTypedUser(e.currentTarget.value)}
        />
        <PasswordInput
          label={tm("password")}
          description={keeps ? t("keepPassword") : preset !== "other" ? tm("needs.appPassword") : undefined}
          inputWrapperOrder={["label", "input", "description", "error"]}
          autoComplete="new-password"
          value={password}
          error={errs.password}
          onChange={(e) => setPassword(e.currentTarget.value)}
        />
      </div>
      {errs.server && (
        <p role="alert" className="m-0 text-[13px] text-danger">
          {errs.server}
        </p>
      )}
      <FormActions onCancel={onClose}>
        <SubmitButton disabled={missing} loading={save.isPending}>
          {t("save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
