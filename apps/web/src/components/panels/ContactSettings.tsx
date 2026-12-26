"use client";

import { Alert, Anchor, Button, FileButton, PasswordInput, TextInput } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { ApiError } from "@bragnan/sdk";
import {
  IconAlertTriangle,
  IconBrandGoogle,
  IconBrandWindows,
  IconFileText,
  IconSearch,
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
  useContactAccounts,
  useContacts,
  useCreateContactAccount,
  useDeleteContactAccount,
  useImportContacts,
  useStartContactsOAuth,
  useSyncContactAccount,
  useUpdateContactAccount,
  type ContactAccount,
  type ContactCard,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useRelativeTime } from "@/lib/time";
import { BrandLogo, ServiceMark } from "../BrandLogo";
import { DisabledReason, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { Select } from "../Select";
import { OpenOption } from "./OptionsSettings";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

type Provider = "google" | "microsoft";

/** CardDAV services people use most, to fill the address; every value stays editable. */
const presets = {
  icloud: "https://contacts.icloud.com",
  fastmail: "https://carddav.fastmail.com",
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
  google: IconBrandGoogle,
  microsoft: IconBrandWindows,
  carddav: IconServer,
  file: IconFileText,
};

/** What phones and address books export; some systems know no type for it. */
const VCARD = ".vcf,.vcard,text/vcard,text/x-vcard";

/** My Bragnan → Contacts (ADR-0192): the address books the assistant may look into, and what is in them. */
export function ContactSettings() {
  const t = useTranslations("contacts");
  const tc = useTranslations();
  const { data, isLoading, error, refetch } = useContactAccounts();
  const start = useStartContactsOAuth();
  const file = useImportContacts();
  const notify = useNotify();
  const [adding, setAdding] = useState(false);
  const [editing, setEditing] = useState<ContactAccount | null>(null);
  const admin = useCan("connections");
  const off = data ? !data.on : false;
  const signIn = (provider: Provider, account_id?: string) =>
    start.mutate({ provider, account_id }, { onSuccess: (r) => goToSignIn(r.url), onError: notify.error });
  const give = (f: File | null, account_id?: string) => {
    if (!f) return;
    file.mutate(
      { file: f, account_id },
      { onSuccess: (r) => notify.saved(t("imported", { count: r.contacts })), onError: notify.error },
    );
  };

  return (
    <div className="flex flex-col gap-4">
      <Card
        id="contact-accounts"
        title={t("title")}
        intro={t("intro")}
        actions={
          <>
            {(["google", "microsoft"] as const).map((p) => (
              <DisabledReason key={p} reason={off ? t("offShort") : data && !data[p] ? t("notSetUp") : null}>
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
                  disabled={off || !data?.[p]}
                  loading={start.isPending && start.variables?.provider === p && !start.variables.account_id}
                  onClick={() => signIn(p)}
                >
                  {t(`kinds.${p}`)}
                </Button>
              </DisabledReason>
            ))}
            <DisabledReason reason={off ? t("offShort") : null}>
              <Button
                size="xs"
                variant="default"
                leftSection={<IconServer size={14} aria-hidden="true" />}
                disabled={off}
                onClick={() => setAdding(true)}
              >
                {t("add.carddav")}
              </Button>
            </DisabledReason>
            <DisabledReason reason={off ? t("offShort") : null}>
              <FileButton accept={VCARD} disabled={off} onChange={(f) => give(f)}>
                {(props) => (
                  <Button
                    {...props}
                    size="xs"
                    variant="default"
                    leftSection={<IconFileText size={14} aria-hidden="true" />}
                    disabled={off}
                    loading={file.isPending && !file.variables?.account_id}
                  >
                    {t("add.file")}
                  </Button>
                )}
              </FileButton>
            </DisabledReason>
          </>
        }
      >
        {off && (
          <Alert color="yellow" icon={<IconAlertTriangle size={18} aria-hidden="true" />}>
            {t("off")}
          </Alert>
        )}
        {data && !off && (!data.google || !data.microsoft) && (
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
                off={off}
                canSignIn={a.kind === "google" || a.kind === "microsoft" ? data[a.kind] : false}
                signingIn={start.isPending && start.variables?.account_id === a.id}
                reading={file.isPending && file.variables?.account_id === a.id}
                onSignIn={() => signIn(a.kind as Provider, a.id)}
                onFile={(f) => give(f, a.id)}
                onEdit={() => setEditing(a)}
              />
            ))}
          </ul>
        )}
      </Card>
      {Boolean(data?.accounts.length) && <Look />}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("carddav.title")}>
        <CardDavForm onClose={() => setAdding(false)} />
      </FormModal>
      {editing && <EditAccount key={editing.id} account={editing} onClose={() => setEditing(null)} />}
    </div>
  );
}

function useProblem() {
  const t = useTranslations("contacts");
  return (status: string) => (t.has(`problems.${status}`) ? t(`problems.${status}`) : t("problems.other"));
}

function AccountRow({
  account: a,
  off,
  canSignIn,
  signingIn,
  reading,
  onSignIn,
  onFile,
  onEdit,
}: {
  account: ContactAccount;
  off: boolean;
  canSignIn: boolean;
  signingIn: boolean;
  reading: boolean;
  onSignIn: () => void;
  onFile: (file: File | null) => void;
  onEdit: () => void;
}) {
  const t = useTranslations("contacts");
  const ago = useRelativeTime();
  const notify = useNotify();
  const sync = useSyncContactAccount();
  const remove = useDeleteContactAccount();
  const problem = useProblem();
  const Icon = icons[a.kind] ?? IconServer;
  const ok = a.status === "ok";
  const isFile = a.kind === "file";
  const signInAgain = (a.kind === "google" || a.kind === "microsoft") && a.status === "needs_sign_in";
  const who = a.oauth_account ?? a.username;
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex items-start gap-3">
        <Icon size={20} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <b className="block truncate text-[13px] font-medium">{a.label}</b>
          <small className="block text-[11px] text-muted">
            {[t(`kinds.${a.kind}`), who !== a.label && who, t("count", { count: a.contacts })]
              .filter(Boolean)
              .join(" · ")}
            {a.synced_at && ` · ${t(isFile ? "given" : "synced", { date: ago(a.synced_at) })}`}
          </small>
        </div>
        <InfoBadge
          info={isFile ? t("statusInfo.file") : ok ? t("statusInfo.ok") : t("statusInfo.error")}
          variant="light"
          color={isFile ? "gray" : ok ? "accent" : "red"}
        >
          {isFile ? t("status.file") : ok ? t("status.ok") : t("status.error")}
        </InfoBadge>
      </div>
      {!ok && (
        <Alert color="red" p="xs" icon={<IconAlertTriangle size={16} aria-hidden="true" />}>
          {problem(a.status)}
          {a.given_up && !signInAgain && ` ${t("givenUp")}`}
        </Alert>
      )}
      <div className="flex flex-wrap gap-2">
        {signInAgain && (
          <DisabledReason reason={off ? t("offShort") : canSignIn ? null : t("notSetUp")}>
            <Button size="xs" loading={signingIn} disabled={off || !canSignIn} onClick={onSignIn}>
              {t("signInAgain")}
            </Button>
          </DisabledReason>
        )}
        {isFile ? (
          <DisabledReason reason={off ? t("offShort") : null}>
            <FileButton accept={VCARD} disabled={off} onChange={onFile}>
              {(props) => (
                <Button {...props} size="xs" variant="default" disabled={off} loading={reading}>
                  {t("replaceFile")}
                </Button>
              )}
            </FileButton>
          </DisabledReason>
        ) : (
          <DisabledReason reason={off ? t("offShort") : null}>
            <Button
              size="xs"
              variant="default"
              disabled={off}
              loading={sync.isPending}
              onClick={() =>
                sync.mutate(a.id, {
                  onSuccess: (r) =>
                    r.status === "ok"
                      ? notify.saved(t("syncedNow", { count: r.contacts }))
                      : notify.warn(problem(r.status)),
                  onError: notify.error,
                })
              }
            >
              {t("syncNow")}
            </Button>
          </DisabledReason>
        )}
        <Button size="xs" variant="default" onClick={onEdit}>
          {t("edit")}
        </Button>
        <Button
          size="xs"
          variant="subtle"
          color="red"
          loading={remove.isPending}
          onClick={async () => {
            const message = t(isFile ? "deleteFileConfirm" : "deleteConfirm", { name: a.label });
            if (await confirmAction({ message, confirmLabel: t("delete") }))
              remove.mutate(a.id, { onError: notify.error });
          }}
        >
          {t("delete")}
        </Button>
      </div>
    </li>
  );
}

/** What the assistant finds, for the person to see it too. */
function Look() {
  const t = useTranslations("contacts");
  const tc = useTranslations();
  const [words, setWords] = useState("");
  const [q] = useDebouncedValue(words.trim(), 250);
  const { data, error } = useContacts(q);
  return (
    <Card id="contact-list" title={t("look.title")} intro={t("look.intro")}>
      <TextInput
        type="search"
        aria-label={t("look.field")}
        placeholder={t("look.field")}
        leftSection={<IconSearch size={16} aria-hidden="true" />}
        value={words}
        maxLength={200}
        onChange={(e) => setWords(e.currentTarget.value)}
      />
      {error ? (
        <Notice role="alert">{errorMessage(error, tc)}</Notice>
      ) : !data ? (
        <ListSkeleton rows={3} />
      ) : !data.contacts.length ? (
        <Empty>{q ? t("look.nobody") : t("look.none")}</Empty>
      ) : (
        <>
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("look.title")}>
            {data.contacts.map((c) => (
              <ContactRow key={c.id} contact={c} />
            ))}
          </ul>
          {data.more && <p className="m-0 text-xs text-muted">{t("look.more")}</p>}
        </>
      )}
    </Card>
  );
}

function ContactRow({ contact: c }: { contact: ContactCard }) {
  const work = [c.job, c.organization].filter(Boolean).join(", ");
  return (
    <li className="flex flex-col gap-1 rounded-xl border border-line px-3 py-2">
      <div className="flex items-baseline justify-between gap-3">
        <b className="min-w-0 truncate text-[13px] font-medium">
          {c.name}
          {c.nickname && <span className="font-normal text-muted"> ({c.nickname})</span>}
        </b>
        <small className="shrink-0 text-[11px] text-muted">{c.account}</small>
      </div>
      {work && <small className="text-[11px] text-muted">{work}</small>}
      {c.emails.length + c.phones.length > 0 && (
        <div className="flex flex-wrap gap-x-4 gap-y-1 text-xs">
          {c.emails.map((e) => (
            <Anchor
              key={e.value}
              size="xs"
              className="break-all"
              href={`mailto:${encodeURIComponent(e.value)}`}
            >
              {e.value}
            </Anchor>
          ))}
          {c.phones.map((p) => (
            <Anchor key={p.value} size="xs" dir="ltr" href={`tel:${p.value.replace(/[^+\d]/g, "")}`}>
              {p.value}
            </Anchor>
          ))}
        </div>
      )}
    </li>
  );
}

/** Field errors of an account form, in this screen's words. */
function useAccountErrors(err: unknown) {
  const tc = useTranslations();
  const t = useTranslations("contacts");
  const errs = fieldErrors(err, tc);
  if (err instanceof ApiError) {
    for (const f of err.fields) {
      if (t.has(`problems.${f.code}`)) errs[f.field] = t(`problems.${f.code}`);
    }
  }
  return errs;
}

function CardDavForm({ onClose }: { onClose: () => void }) {
  const t = useTranslations("contacts");
  const notify = useNotify();
  const create = useCreateContactAccount();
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
          { label, url: url.trim(), username: username.trim(), password },
          {
            onSuccess: (r) => {
              notify.saved(t("imported", { count: r.contacts }));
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
        label={t("carddav.service")}
        value={preset}
        allowDeselect={false}
        data={(Object.keys(presets) as Preset[]).map((p) => ({
          value: p,
          label: t(`carddav.presets.${p}`),
          icon: presetIcons[p],
        }))}
        onChange={(p) => {
          const chosen = (p ?? "other") as Preset;
          setPreset(chosen);
          setUrl(presets[chosen]);
        }}
      />
      <p className="m-0 text-xs text-muted" role="note">
        {t(`carddav.help.${preset}`)}
      </p>
      <TextInput
        label={t("carddav.url")}
        description={t(preset === "nextcloud" ? "carddav.nextcloudUrl" : "carddav.urlHint")}
        required
        type="url"
        value={url}
        error={errs.url}
        onChange={(e) => setUrl(e.currentTarget.value)}
      />
      <TextInput
        label={t("carddav.username")}
        required
        autoComplete="username"
        value={username}
        error={errs.username}
        onChange={(e) => setUsername(e.currentTarget.value)}
      />
      <PasswordInput
        label={t("carddav.password")}
        description={t("carddav.passwordHint")}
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

function EditAccount({ account: a, onClose }: { account: ContactAccount; onClose: () => void }) {
  const t = useTranslations("contacts");
  const tc = useTranslations("common");
  const notify = useNotify();
  const update = useUpdateContactAccount();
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
        {a.kind === "carddav" && (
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
