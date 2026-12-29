"use client";

import {
  Anchor,
  Button,
  Collapse,
  PasswordInput,
  SegmentedControl,
  Textarea,
  TextInput,
  UnstyledButton,
} from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconChevronDown,
  IconCreditCard,
  IconExternalLink,
  IconPlugConnected,
  IconRefresh,
  IconStar,
  IconTrash,
} from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import {
  useCardIssuerBilling,
  useCardIssuerCatalog,
  useCardIssuers,
  useCheckCardIssuer,
  useCloseIssuedCard,
  useConnectCardIssuer,
  useDefaultCardIssuer,
  useDisconnectCardIssuer,
  useIssuedCards,
  useSignInCardIssuer,
  useUpdateCardIssuer,
  type CardIssuer,
  type CardIssuerEntry,
  type IssuedCard,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { useSure } from "@/lib/useSure";
import { InfoBadge, SubmitButton, Explained } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { useNotify } from "../ui";
import { Select } from "../../Select";
import { CountrySelect } from "../../CountrySelect";

/** The billing details a checkout may ask for, kept on a connection (never a credential). */
const BILLING = [
  "holder",
  "address_line1",
  "address_line2",
  "postal_code",
  "city",
  "region",
  "country",
] as const;

/** Codes a check or a card can fail with that have words of their own. */
const ERRORS = new Set([
  "unauthorized",
  "forbidden",
  "rejected",
  "not_found",
  "rate_limited",
  "denied",
  "unsupported",
  "invalid_credentials",
  "not_allowed",
  "unreachable",
  "invalid_response",
  "unchecked",
  "not_kept",
]);

const STATE_COLORS: Record<string, string> = {
  approval: "yellow",
  active: "green",
  frozen: "blue",
  closed: "gray",
  failed: "red",
};

/**
 * Virtual cards (ADR-0079): the card issuers the person connected, and the cards the assistant
 * made there, one per purchase, limited to its amount and closed afterwards. Card numbers are
 * never shown here: they are read from the issuer when a checkout is filled.
 */
export function CardIssuersSection() {
  const t = useTranslations("vault.issuers");
  const catalog = useCardIssuerCatalog();
  const issuers = useCardIssuers();
  const cards = useIssuedCards();
  const [connecting, setConnecting] = useState(false);
  const [editing, setEditing] = useState<CardIssuer | null>(null);
  const list = issuers.data ?? [];
  const made = cards.data ?? [];
  const entryOf = (kind: string) => catalog.data?.find((e) => e.kind === kind);
  return (
    <section className="flex flex-col gap-3" aria-labelledby="vault-card-issuers">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h3 id="vault-card-issuers" className="m-0 text-base font-semibold text-ink">
          {t("title")}
        </h3>
        <Button
          size="xs"
          leftSection={<IconPlugConnected size={14} aria-hidden="true" />}
          onClick={() => setConnecting(true)}
          loading={catalog.isLoading}
        >
          {t("connect")}
        </Button>
      </div>
      <p className="m-0 text-sm text-muted">{t("help")}</p>
      {issuers.isSuccess && list.length === 0 && <p className="m-0 text-sm text-muted">{t("none")}</p>}
      {list.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("connectedList")}>
          {list.map((c) => (
            <li key={c.id}>
              <IssuerRow connection={c} entry={entryOf(c.kind)} onEdit={() => setEditing(c)} />
            </li>
          ))}
        </ul>
      )}
      {made.length > 0 && (
        <>
          <h4 className="m-0 mt-2 text-sm font-semibold text-ink">{t("cards.title")}</h4>
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("cards.title")}>
            {made.map((c) => (
              <li key={c.id}>
                <IssuedRow card={c} />
              </li>
            ))}
          </ul>
        </>
      )}
      <FormModal opened={connecting} onClose={() => setConnecting(false)} title={t("connect")} size="lg">
        {catalog.data ? (
          <ConnectForm entries={catalog.data} onDone={() => setConnecting(false)} />
        ) : (
          catalog.isError && (
            <Alert color="red" variant="light">
              {t("errors.failed")}
            </Alert>
          )
        )}
      </FormModal>
      <FormModal
        opened={editing !== null}
        onClose={() => setEditing(null)}
        title={editing ? t("editTitle", { name: editing.label }) : ""}
        size="lg"
      >
        {editing && entryOf(editing.kind) && (
          <EditForm connection={editing} entry={entryOf(editing.kind)!} onDone={() => setEditing(null)} />
        )}
      </FormModal>
    </section>
  );
}

function errorText(t: ReturnType<typeof useTranslations>, code: string | null | undefined): string {
  return code && ERRORS.has(code) ? t(`errors.${code}`) : t("errors.failed");
}

function IssuerRow({
  connection: c,
  entry,
  onEdit,
}: {
  connection: CardIssuer;
  entry: CardIssuerEntry | undefined;
  onEdit: () => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("vault.issuers");
  const notify = useNotify();
  const check = useCheckCardIssuer();
  const makeDefault = useDefaultCardIssuer();
  const signIn = useSignInCardIssuer();
  const disconnect = useDisconnectCardIssuer();
  const name = entry?.name ?? c.kind;
  return (
    <div className="flex flex-col gap-2 rounded-xl border border-line bg-bg px-3 py-2">
      <div className="flex flex-wrap items-center gap-2">
        <IconCreditCard size={16} aria-hidden="true" className="text-accent" />
        <span className="text-sm font-medium text-ink">{c.label}</span>
        {c.label !== name && <span className="text-xs text-muted">{name}</span>}
        <InfoBadge
          info={t(`statusInfo.${c.status}`)}
          size="xs"
          variant="light"
          color={c.status === "active" ? "green" : c.status === "sign_in" ? "yellow" : "red"}
        >
          {t(`status.${c.status}`)}
        </InfoBadge>
        {c.environment === "sandbox" && (
          <InfoBadge info={t("sandboxInfo")} size="xs" variant="light" color="violet">
            {t("sandbox")}
          </InfoBadge>
        )}
        {c.is_default && (
          <InfoBadge info={t("defaultInfo")} size="xs" variant="light">
            {t("default")}
          </InfoBadge>
        )}
      </div>
      {(c.account_name || c.currencies.length > 0) && (
        <span className="text-xs text-muted">
          {[c.account_name, c.currencies.join(", ")].filter(Boolean).join(" · ")}
        </span>
      )}
      {c.status === "failed" && (
        <Alert color="red" variant="light" p="xs">
          {errorText(t, c.error)}
        </Alert>
      )}
      <div className="flex flex-wrap gap-2">
        {c.status === "sign_in" || (entry?.capabilities.sign_in && c.status === "failed") ? (
          <Explained info={tips("issuer.allow")}>
            <Button
              size="xs"
              loading={signIn.isPending}
              leftSection={<IconExternalLink size={14} aria-hidden="true" />}
              onClick={() =>
                signIn.mutate(c.id, {
                  onSuccess: (r) => window.location.assign(r.url),
                  onError: (e) => notify.error(e),
                })
              }
            >
              {t("allow", { name })}
            </Button>
          </Explained>
        ) : (
          <Explained info={tips("issuer.check")}>
            <Button
              size="xs"
              variant="default"
              loading={check.isPending}
              leftSection={<IconRefresh size={14} aria-hidden="true" />}
              onClick={() =>
                check.mutate(c.id, {
                  onSuccess: (r) =>
                    r.status === "active"
                      ? notify.saved(t("checked"))
                      : notify.error(new Error(errorText(t, r.error))),
                  onError: (e) => notify.error(e),
                })
              }
            >
              {t("check")}
            </Button>
          </Explained>
        )}
        {!c.is_default && (
          <Explained info={tips("issuer.makeDefault")}>
            <Button
              size="xs"
              variant="default"
              loading={makeDefault.isPending}
              leftSection={<IconStar size={14} aria-hidden="true" />}
              onClick={() => makeDefault.mutate(c.id, { onError: (e) => notify.error(e) })}
            >
              {t("makeDefault")}
            </Button>
          </Explained>
        )}
        <Button size="xs" variant="default" onClick={onEdit}>
          {t("edit")}
        </Button>
        <Button
          size="xs"
          variant="subtle"
          color="red"
          loading={disconnect.isPending}
          leftSection={<IconTrash size={14} aria-hidden="true" />}
          onClick={async () => {
            const asked = {
              message: t("confirmDisconnect", { name: c.label }),
              confirmLabel: t("disconnect"),
            };
            if (await confirmAction(asked)) disconnect.mutate(c.id, { onError: (e) => notify.error(e) });
          }}
        >
          {t("disconnect")}
        </Button>
      </div>
    </div>
  );
}

function IssuedRow({ card: c }: { card: IssuedCard }) {
  const t = useTranslations("vault.issuers");
  const format = useFormatter();
  const notify = useNotify();
  const sure = useSure();
  const close = useCloseIssuedCard();
  const open = c.state === "approval" || c.state === "active" || c.state === "frozen";
  const closing = open && c.error?.startsWith("close_");
  return (
    <div className="flex items-start justify-between gap-3 rounded-xl border border-line bg-bg px-3 py-2">
      <div className="flex min-w-0 flex-col gap-1">
        <span className="truncate text-sm text-ink">
          {t("cards.line", { amount: c.amount, currency: c.currency, merchant: c.merchant })}
        </span>
        <span className="truncate text-xs text-muted">
          {[
            c.issuer,
            c.last4 ? t("cards.ending", { last4: c.last4 }) : null,
            format.dateTime(new Date(c.created_at), { dateStyle: "medium", timeStyle: "short" }),
            open && !closing
              ? t("cards.closesAt", {
                  time: format.dateTime(new Date(c.close_after), { timeStyle: "short" }),
                })
              : null,
            closing ? t("cards.closeRetry") : null,
            c.state === "failed" ? errorText(t, c.error) : null,
          ]
            .filter(Boolean)
            .join(" · ")}
        </span>
      </div>
      <span className="flex shrink-0 items-center gap-2">
        <InfoBadge
          info={t(`cards.stateInfo.${c.state}`)}
          size="xs"
          variant="light"
          color={STATE_COLORS[c.state] ?? "gray"}
        >
          {t(`cards.state.${c.state}`)}
        </InfoBadge>
        {open && (
          <Button
            size="compact-xs"
            variant="default"
            loading={close.isPending}
            aria-label={t("cards.closeOne", { merchant: c.merchant })}
            onClick={() =>
              void sure("virtualCard", { merchant: c.merchant }, () =>
                close.mutate(c.id, { onError: (e) => notify.error(e) }),
              )
            }
          >
            {t("cards.close")}
          </Button>
        )}
      </span>
    </div>
  );
}

/** What an issuer can do, in badges with their explanation. */
function Capabilities({ entry }: { entry: CardIssuerEntry }) {
  const t = useTranslations("vault.issuers.capability");
  const c = entry.capabilities;
  const shown: [string, boolean][] = [
    [c.reveals_number ? "fills" : "personFills", true],
    ["singleUse", c.single_use],
    ["approval", c.approval_per_card],
    ["sandbox", c.sandbox],
  ];
  return (
    <div className="flex flex-wrap gap-1">
      {shown
        .filter(([, on]) => on)
        .map(([key]) => (
          <InfoBadge key={key} info={t(`${key}Info`)} size="xs" variant="light">
            {t(key)}
          </InfoBadge>
        ))}
    </div>
  );
}

function CredentialFields({
  entry,
  sandbox,
  values,
  errors,
  onChange,
  keepSaved,
}: {
  entry: CardIssuerEntry;
  sandbox: boolean;
  values: Record<string, string>;
  errors: Record<string, string>;
  onChange: (key: string, value: string) => void;
  /** Editing: a field left empty keeps what is saved. */
  keepSaved?: boolean;
}) {
  const t = useTranslations("vault.issuers");
  return (
    <div className="grid gap-3">
      {entry.fields
        .filter((f) => !f.sandbox_only || sandbox)
        .map((f) => {
          const help = `fieldHelp.${entry.kind}.${f.key}`;
          const common = {
            label: t(`fields.${f.key}`),
            description: t.has(help) ? t(help) : undefined,
            required: !f.optional && !keepSaved,
            value: values[f.key] ?? "",
            error: errors[`credentials.${f.key}`],
            placeholder: keepSaved ? t("keepSaved") : undefined,
            autoComplete: "off",
          };
          if (f.multiline)
            return (
              <Textarea
                key={f.key}
                {...common}
                autosize
                minRows={3}
                maxRows={8}
                classNames={{ input: "font-mono" }}
                onChange={(e) => onChange(f.key, e.currentTarget.value)}
              />
            );
          return f.secret ? (
            <PasswordInput key={f.key} {...common} onChange={(e) => onChange(f.key, e.currentTarget.value)} />
          ) : (
            <TextInput key={f.key} {...common} onChange={(e) => onChange(f.key, e.currentTarget.value)} />
          );
        })}
    </div>
  );
}

function BillingFields({
  values,
  errors,
  onChange,
  startOpen,
}: {
  values: Record<string, string>;
  errors: Record<string, string>;
  onChange: (key: string, value: string) => void;
  startOpen?: boolean;
}) {
  const t = useTranslations("vault.issuers");
  const [open, setOpen] = useState(Boolean(startOpen));
  return (
    <div className="flex flex-col gap-2">
      <UnstyledButton
        className="flex items-center gap-1 text-sm font-medium text-ink"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
      >
        <IconChevronDown
          size={14}
          aria-hidden="true"
          className={open ? "rotate-180 transition-transform" : "transition-transform"}
        />
        {t("billingTitle")}
      </UnstyledButton>
      <Collapse expanded={open}>
        <p className="m-0 mb-2 text-xs text-muted">{t("billingHelp")}</p>
        <div className="grid gap-3 sm:grid-cols-2">
          {BILLING.map((k) => {
            const common = {
              label: t(`billing.${k}`),
              value: values[k] ?? "",
              error: errors[`billing.${k}`],
            };
            return k === "country" ? (
              <CountrySelect key={k} {...common} onChange={(v) => onChange(k, v)} />
            ) : (
              <TextInput
                key={k}
                {...common}
                autoComplete="off"
                maxLength={120}
                onChange={(e) => onChange(k, e.currentTarget.value)}
              />
            );
          })}
        </div>
      </Collapse>
    </div>
  );
}

function ConnectForm({ entries, onDone }: { entries: CardIssuerEntry[]; onDone: () => void }) {
  const t = useTranslations("vault.issuers");
  const tc = useTranslations();
  const notify = useNotify();
  const connect = useConnectCardIssuer();
  const signIn = useSignInCardIssuer();
  const [kind, setKind] = useState<string | null>(null);
  const [sandbox, setSandbox] = useState(false);
  const [label, setLabel] = useState("");
  const [credentials, setCredentials] = useState<Record<string, string>>({});
  const [billing, setBilling] = useState<Record<string, string>>({});
  const [errors, setErrors] = useState<Record<string, string>>({});
  const entry = entries.find((e) => e.kind === kind);
  const pick = (k: string | null) => {
    setKind(k);
    setCredentials({});
    setErrors({});
    const e = entries.find((x) => x.kind === k);
    setLabel(e?.name ?? "");
    setSandbox(false);
  };
  const submit = (ev: React.FormEvent) => {
    ev.preventDefault();
    if (!entry) return;
    setErrors({});
    const only = (m: Record<string, string>) =>
      Object.fromEntries(Object.entries(m).filter(([, v]) => v.trim() !== ""));
    connect.mutate(
      {
        kind: entry.kind,
        environment: sandbox ? "sandbox" : "live",
        label: label.trim(),
        credentials: only(credentials),
        billing: only(billing),
      },
      {
        onSuccess: (c) => {
          if (c.status === "sign_in") {
            // Allowed on the issuer's own site, which sends the browser back here.
            signIn.mutate(c.id, {
              onSuccess: (r) => window.location.assign(r.url),
              onError: (e) => notify.error(e),
            });
            return;
          }
          if (c.status === "active") notify.saved(t("connected"));
          else notify.error(new Error(errorText(t, c.error)));
          onDone();
        },
        onError: (err) => {
          const f = fieldErrors(err, tc);
          setErrors(f);
          if (Object.keys(f).length === 0 || !(err instanceof ApiError)) notify.error(err);
        },
      },
    );
  };
  return (
    <form onSubmit={submit} className="flex flex-col gap-4" aria-label={t("connect")}>
      <Select
        data-autofocus
        required
        label={t("issuer")}
        placeholder={t("issuerPlaceholder")}
        data={entries.map((e) => ({ value: e.kind, label: e.name }))}
        value={kind}
        onChange={pick}
        nothingFoundMessage={t("noIssuerFound")}
      />
      {entry && (
        <>
          <div className="flex flex-col gap-2 rounded-xl border border-line bg-surface p-3">
            <span className="text-xs text-muted">
              {t("where", { regions: entry.regions.join(", "), currencies: entry.currencies.join(", ") })}
            </span>
            <Capabilities entry={entry} />
            {entry.audience === "business" && (
              <Alert color="yellow" variant="light" p="xs">
                {t("businessOnly")}
              </Alert>
            )}
            {!entry.capabilities.reveals_number && (
              <p className="m-0 text-xs text-muted">{t("personFillsHelp")}</p>
            )}
            <div className="flex flex-wrap gap-3 text-xs">
              <Anchor href={entry.credentials_url} target="_blank" rel="noreferrer" size="xs">
                {t("getCredentials", { name: entry.name })}
              </Anchor>
              <Anchor href={entry.docs_url} target="_blank" rel="noreferrer" size="xs">
                {t("docs")}
              </Anchor>
            </div>
          </div>
          {entry.capabilities.sandbox && (
            <SegmentedControl
              size="xs"
              value={sandbox ? "sandbox" : "live"}
              onChange={(v) => setSandbox(v === "sandbox")}
              aria-label={t("environment")}
              data={[
                { value: "live", label: t("live") },
                { value: "sandbox", label: t("sandbox") },
              ]}
            />
          )}
          <TextInput
            required
            label={t("label")}
            description={t("labelHelp")}
            maxLength={60}
            value={label}
            onChange={(e) => setLabel(e.currentTarget.value)}
            error={errors.label}
          />
          <CredentialFields
            entry={entry}
            sandbox={sandbox}
            values={credentials}
            errors={errors}
            onChange={(k, v) => setCredentials((c) => ({ ...c, [k]: v }))}
          />
          <BillingFields
            values={billing}
            errors={errors}
            onChange={(k, v) => setBilling((b) => ({ ...b, [k]: v }))}
          />
          {entry.capabilities.sign_in && (
            <p className="m-0 text-xs text-muted">{t("signInNext", { name: entry.name })}</p>
          )}
        </>
      )}
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!entry} loading={connect.isPending || signIn.isPending}>
          {entry?.capabilities.sign_in ? t("continue") : t("connectButton")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function EditForm({
  connection,
  entry,
  onDone,
}: {
  connection: CardIssuer;
  entry: CardIssuerEntry;
  onDone: () => void;
}) {
  const t = useTranslations("vault.issuers");
  const tc = useTranslations();
  const notify = useNotify();
  const saved = useCardIssuerBilling(connection.id);
  const update = useUpdateCardIssuer();
  const [credentials, setCredentials] = useState<Record<string, string>>({});
  const [billing, setBilling] = useState<Record<string, string> | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const shownBilling = billing ?? saved.data ?? {};
  const submit = (ev: React.FormEvent) => {
    ev.preventDefault();
    setErrors({});
    update.mutate(
      {
        id: connection.id,
        body: {
          credentials,
          billing: Object.fromEntries(Object.entries(shownBilling).filter(([, v]) => v.trim() !== "")),
        },
      },
      {
        onSuccess: (c) => {
          if (c.status === "failed") notify.error(new Error(errorText(t, c.error)));
          else notify.saved();
          onDone();
        },
        onError: (err) => {
          const f = fieldErrors(err, tc);
          setErrors(f);
          if (Object.keys(f).length === 0) notify.error(err);
        },
      },
    );
  };
  return (
    <form
      onSubmit={submit}
      className="flex flex-col gap-4"
      aria-label={t("editTitle", { name: connection.label })}
    >
      {!entry.capabilities.sign_in && <p className="m-0 text-xs text-muted">{t("editHelp")}</p>}
      <CredentialFields
        entry={entry}
        sandbox={connection.environment === "sandbox"}
        values={credentials}
        errors={errors}
        keepSaved
        onChange={(k, v) => setCredentials((c) => ({ ...c, [k]: v }))}
      />
      <BillingFields
        startOpen
        values={shownBilling}
        errors={errors}
        onChange={(k, v) => setBilling({ ...shownBilling, [k]: v })}
      />
      <FormActions onCancel={onDone}>
        <Button type="submit" loading={update.isPending}>
          {t("save")}
        </Button>
      </FormActions>
    </form>
  );
}
