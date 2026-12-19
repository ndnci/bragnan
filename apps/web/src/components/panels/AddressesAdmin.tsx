"use client";

import {
  ActionIcon,
  Alert,
  Anchor,
  Button,
  CopyButton,
  NumberInput,
  PasswordInput,
  Switch,
  TextInput,
  Tooltip,
} from "@mantine/core";
import { IconCheck, IconCopy, IconRefresh, IconWorldWww } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { InfoBadge, SubmitButton } from "@/components/Explain";
import { FormActions, FormModal } from "@/components/FormModal";
import {
  useAddressesAdmin,
  useCheckAddressesDomain,
  useSetUpAddressesDomain,
  type MailDomain,
  type MailProvider,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { Card, PanelSkeleton, useNotify } from "./ui";
import { Select } from "../Select";

/** Administration → Email domain (ADR-0074): the domain people's addresses are at. */
export function AddressesAdmin() {
  const t = useTranslations("addresses.admin");
  const tc = useTranslations();
  const view = useAddressesAdmin();
  const openSettings = useUi((s) => s.openSettings);
  const [open, setOpen] = useState(false);

  if (view.isPending) return <PanelSkeleton />;
  if (view.isError) return <Alert color="red">{errorMessage(view.error, tc)}</Alert>;
  const v = view.data;

  if (!v.installed)
    return (
      <Card
        id="addresses-install"
        title={t("title")}
        intro={t("notInstalled")}
        actions={
          <Button size="xs" onClick={() => openSettings("server")}>
            {t("openServer")}
          </Button>
        }
      />
    );
  if (!v.reachable)
    return (
      <Card id="addresses-silent" title={t("title")}>
        <Alert color="yellow">{t("silent")}</Alert>
      </Card>
    );
  if (!v.domain)
    return (
      <Card
        id="addresses-domain"
        title={t("title")}
        intro={t("intro")}
        actions={
          <Button size="xs" leftSection={<IconWorldWww size={14} />} onClick={() => setOpen(true)}>
            {t("setUp")}
          </Button>
        }
      >
        <ol className="m-0 flex list-decimal flex-col gap-1 ps-5 text-sm">
          <li>{t("steps.provider")}</li>
          <li>{t("steps.domain")}</li>
          <li>{t("steps.records")}</li>
        </ol>
        <FormModal opened={open} onClose={() => setOpen(false)} title={t("setUp")} size="lg">
          <DomainForm providers={v.providers} choices={v.domain_choices} onDone={() => setOpen(false)} />
        </FormModal>
      </Card>
    );
  return <Domain domain={v.domain} />;
}

/** The value of a field as the form keeps it. */
type Values = Record<string, string | number | boolean>;

function initial(p: MailProvider | undefined): Values {
  const out: Values = {};
  for (const f of p?.config_fields ?? []) {
    const d = f.default;
    if (typeof d === "string" || typeof d === "number" || typeof d === "boolean") out[f.key] = d;
  }
  return out;
}

/** A field's name: Relaynest's keys (`apiKey`, `region`) as words. */
function words(key: string) {
  const spaced = key.replace(/([a-z0-9])([A-Z])/g, "$1 $2").replace(/[_-]+/g, " ");
  return spaced.charAt(0).toUpperCase() + spaced.slice(1).toLowerCase();
}

/** The provider setting that turns receiving on, set by the form's own switch. */
const RECEIVING = "receivingEnabled";

function DomainForm({
  providers,
  choices,
  onDone,
}: {
  providers: MailProvider[];
  /** The instance's verified domains and its main domain (Administration → Domains). */
  choices: string[];
  onDone: () => void;
}) {
  const t = useTranslations("addresses.admin");
  const tc = useTranslations();
  const notify = useNotify();
  const save = useSetUpAddressesDomain();
  const [key, setKey] = useState(providers[0]?.key ?? "");
  const provider = providers.find((p) => p.key === key);
  const [values, setValues] = useState<Values>(() => initial(provider));
  const [domain, setDomain] = useState(choices[0] ?? "");
  const [receiving, setReceiving] = useState(true);
  const errs = fieldErrors(save.error, tc);
  const fields = (provider?.config_fields ?? []).filter((f) => f.key !== RECEIVING);
  const missing =
    !domain.trim() ||
    !provider ||
    fields.some((f) => f.required && (values[f.key] === undefined || values[f.key] === ""));
  const set = (k: string, value: string | number | boolean) => setValues((old) => ({ ...old, [k]: value }));

  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate(
          {
            provider: key,
            // A provider that receives only when told to (Resend) follows the switch below.
            config: provider?.config_fields?.some((f) => f.key === RECEIVING)
              ? { ...values, [RECEIVING]: receiving }
              : values,
            domain: domain.trim(),
            receiving,
          },
          {
            onSuccess: () => {
              notify.saved(t("saved"));
              onDone();
            },
          },
        );
      }}
    >
      <Select
        label={t("provider")}
        description={t("providerHelp")}
        data={providers.map((p) => ({ value: p.key, label: p.display_name }))}
        value={key}
        onChange={(k) => {
          const next = providers.find((p) => p.key === k);
          setKey(k ?? "");
          setValues(initial(next));
        }}
        allowDeselect={false}
        required
      />
      {provider?.docs_url && (
        <Anchor href={provider.docs_url} target="_blank" rel="noreferrer" size="xs">
          {t("providerDocs", { provider: provider.display_name })}
        </Anchor>
      )}
      {fields.map((f) => {
        const label = f.label ?? words(f.key);
        const value = values[f.key];
        if (f.type === "boolean")
          return (
            <Switch
              key={f.key}
              label={label}
              checked={Boolean(value)}
              onChange={(e) => set(f.key, e.currentTarget.checked)}
            />
          );
        if (f.type === "select")
          return (
            <Select
              key={f.key}
              label={label}
              data={(f.options ?? []).map((o) => ({ value: o.value, label: o.label }))}
              value={typeof value === "string" ? value : null}
              onChange={(v) => set(f.key, v ?? "")}
              required={f.required}
            />
          );
        if (f.type === "number")
          return (
            <NumberInput
              key={f.key}
              label={label}
              value={typeof value === "number" ? value : ""}
              onChange={(v) => set(f.key, typeof v === "number" ? v : "")}
              required={f.required}
            />
          );
        if (f.type === "secret")
          return (
            <PasswordInput
              key={f.key}
              label={label}
              description={t("secretHelp")}
              value={typeof value === "string" ? value : ""}
              onChange={(e) => set(f.key, e.currentTarget.value)}
              autoComplete="off"
              required={f.required}
            />
          );
        return (
          <TextInput
            key={f.key}
            label={label}
            placeholder={f.placeholder ?? undefined}
            value={typeof value === "string" ? value : ""}
            onChange={(e) => set(f.key, e.currentTarget.value)}
            required={f.required}
          />
        );
      })}
      {errs.config && (
        <Alert color="red">
          {t("providerRefused")} {errs.config}
        </Alert>
      )}
      {choices.length > 0 ? (
        <Select
          creatable
          allowDeselect={false}
          label={t("domain")}
          description={t("domainChoicesHelp")}
          placeholder="mail.example.com"
          data={choices.map((d) => ({ value: d, label: d }))}
          value={domain || null}
          onChange={(v) => setDomain(v ?? "")}
          error={errs.domain}
          required
        />
      ) : (
        <TextInput
          label={t("domain")}
          description={t("domainHelp")}
          placeholder="mail.example.com"
          value={domain}
          onChange={(e) => setDomain(e.currentTarget.value)}
          error={errs.domain}
          required
        />
      )}
      <Switch
        label={t("receiving")}
        description={t("receivingHelp")}
        checked={receiving}
        onChange={(e) => setReceiving(e.currentTarget.checked)}
      />
      {save.isError && !errs.domain && !errs.config && (
        <Alert color="red">{errorMessage(save.error, tc)}</Alert>
      )}
      <FormActions onCancel={onDone}>
        <SubmitButton loading={save.isPending} disabled={missing}>
          {t("create")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

const statusColor: Record<string, string> = {
  verified: "green",
  verifying: "yellow",
  pending: "yellow",
  failed: "red",
};

function Domain({ domain }: { domain: MailDomain }) {
  const t = useTranslations("addresses.admin");
  const notify = useNotify();
  const check = useCheckAddressesDomain();
  const status = ["verified", "verifying", "pending", "failed"].includes(domain.status)
    ? domain.status
    : "pending";
  return (
    <div className="flex flex-col gap-4">
      <Card
        id="addresses-domain"
        title={domain.name}
        intro={domain.ready ? t("ready") : t("notReady")}
        actions={
          <>
            <InfoBadge size="sm" variant="light" color={statusColor[status]} info={t(`status.${status}Info`)}>
              {t(`status.${status}`)}
            </InfoBadge>
            <Button
              size="xs"
              variant="default"
              leftSection={<IconRefresh size={14} />}
              loading={check.isPending}
              onClick={() => check.mutate(undefined, { onError: notify.error })}
            >
              {t("check")}
            </Button>
          </>
        }
      >
        <p className="m-0 text-sm">{t("records")}</p>
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("recordsList")}>
          {domain.records.map((r) => (
            <li
              key={`${r.type}-${r.name}-${r.value}`}
              data-testid={`record-${r.purpose}`}
              className="flex flex-col gap-1.5 rounded-xl border border-line bg-surface p-3"
            >
              <div className="flex flex-wrap items-center gap-2">
                <b className="text-sm">{t(`purpose.${purposeKey(r.purpose)}`)}</b>
                <InfoBadge
                  size="sm"
                  variant="light"
                  color={r.found ? "green" : r.required ? "red" : "gray"}
                  info={t(r.found ? "foundInfo" : r.required ? "missingInfo" : "optionalInfo")}
                >
                  {t(r.found ? "found" : r.required ? "missing" : "optional")}
                </InfoBadge>
              </div>
              <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
                <dt className="text-muted">{t("type")}</dt>
                <dd className="m-0 font-mono">
                  {r.type}
                  {r.priority != null ? ` · ${t("priority", { priority: r.priority })}` : ""}
                </dd>
                <dt className="text-muted">{t("name")}</dt>
                <dd className="m-0 flex min-w-0 items-center gap-1">
                  <span className="font-mono break-all">{r.name}</span>
                  <Copy value={r.name} />
                </dd>
                <dt className="text-muted">{t("value")}</dt>
                <dd className="m-0 flex min-w-0 items-center gap-1">
                  <span className="font-mono break-all">{r.value}</span>
                  <Copy value={r.value} />
                </dd>
              </dl>
              {r.spf_mechanism && !r.found && (
                <p className="m-0 text-xs text-muted">{t("spfMerge", { mechanism: r.spf_mechanism })}</p>
              )}
            </li>
          ))}
        </ul>
        <p className="m-0 text-xs text-muted">{t("afterRecords")}</p>
      </Card>
    </div>
  );
}

function purposeKey(p: string) {
  return [
    "mx",
    "spf",
    "dkim",
    "dmarc",
    "verification",
    "mail_from_mx",
    "mail_from_spf",
    "return_path",
  ].includes(p)
    ? p
    : "other";
}

function Copy({ value }: { value: string }) {
  const t = useTranslations("addresses.admin");
  return (
    <CopyButton value={value}>
      {({ copied, copy }) => (
        <Tooltip label={copied ? t("copied") : t("copy")}>
          <ActionIcon size="sm" variant="subtle" onClick={copy} aria-label={t("copy")}>
            {copied ? <IconCheck size={14} /> : <IconCopy size={14} />}
          </ActionIcon>
        </Tooltip>
      )}
    </CopyButton>
  );
}
