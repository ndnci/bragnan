"use client";

import { Button, FileButton, Textarea, TextInput } from "@mantine/core";
import { IconExternalLink, IconFileText } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import { ApiError, type Schemas } from "@bragnan/sdk";
import { CopyLine } from "@/components/CopyLine";
import { Notice } from "@/components/Notice";
import { goToSignIn, useBankChoices, useConnectBank, useSaveBankKey } from "@/lib/api";
import { countryOptions } from "@/lib/reference";
import { SubmitButton } from "../../Explain";
import { FormActions } from "../../FormModal";
import { Select } from "../../Select";
import { useNotify } from "../ui";
import { useBankErrors } from "./words";

type Overview = Schemas["BankOverview"];

/** A bank of Europe, by Enable Banking: the person's own key first, once, then their bank. */
export function EuropeanBank({ bank, onClose }: { bank: Overview; onClose: () => void }) {
  return bank.key ? (
    <ChooseBank countries={bank.key.countries} onClose={onClose} />
  ) : (
    <KeyForm site={bank.enable_site} redirect={bank.redirect_url} onClose={onClose} />
  );
}

function KeyForm({ site, redirect, onClose }: { site: string; redirect: string; onClose: () => void }) {
  const t = useTranslations("bank.enable");
  const notify = useNotify();
  const save = useSaveBankKey();
  const errs = useBankErrors(save.error);
  const [id, setId] = useState("");
  const [key, setKey] = useState("");
  /** The file is named after the application: its name fills the other field. */
  const take = async (file: File | null) => {
    if (!file) return;
    setKey(await file.text());
    const name = file.name.replace(/\.pem$/i, "");
    if (!id.trim() && /^[0-9a-f-]{36}$/i.test(name)) setId(name);
  };
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate(
          { application_id: id.trim(), key: key.trim() },
          {
            onError: (err) => {
              if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
            },
          },
        );
      }}
    >
      <p className="m-0 text-xs text-muted">{t("intro")}</p>
      <ol className="m-0 flex list-decimal flex-col gap-3 ps-5 text-[13px]">
        <li>
          {t("steps.create")}
          <Button
            component="a"
            href={site}
            target="_blank"
            rel="noopener noreferrer"
            size="xs"
            variant="default"
            className="mt-2 flex w-fit"
            leftSection={<IconExternalLink size={14} aria-hidden="true" />}
          >
            {t("open")}
          </Button>
        </li>
        <li>
          {t("steps.redirect")}
          <div className="mt-2">
            <CopyLine text={redirect} label={t("redirect")} />
          </div>
        </li>
        <li>{t("steps.link")}</li>
        <li>{t("steps.give")}</li>
      </ol>
      <TextInput
        label={t("id")}
        required
        autoComplete="off"
        spellCheck={false}
        dir="ltr"
        maxLength={100}
        value={id}
        error={errs.application_id}
        onChange={(e) => setId(e.currentTarget.value)}
      />
      <Textarea
        label={t("key")}
        description={t("keyHint")}
        required
        autoComplete="off"
        spellCheck={false}
        dir="ltr"
        rows={4}
        placeholder="-----BEGIN PRIVATE KEY-----"
        value={key}
        error={errs.key}
        onChange={(e) => setKey(e.currentTarget.value)}
      />
      <FileButton accept=".pem,.key,application/x-pem-file" onChange={(f) => void take(f)}>
        {(props) => (
          <Button
            {...props}
            size="xs"
            variant="default"
            className="self-start"
            leftSection={<IconFileText size={14} aria-hidden="true" />}
          >
            {t("keyFile")}
          </Button>
        )}
      </FileButton>
      <FormActions onCancel={onClose}>
        <SubmitButton loading={save.isPending} disabled={!id.trim() || !key.trim()}>
          {t("saveKey")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function ChooseBank({ countries, onClose }: { countries: string[]; onClose: () => void }) {
  const t = useTranslations("bank.enable");
  const locale = useLocale();
  const notify = useNotify();
  const connect = useConnectBank();
  const offered = useMemo(
    () => countryOptions(null, locale).filter((c) => countries.includes(c.value)),
    [countries, locale],
  );
  const [country, setCountry] = useState(offered.length === 1 ? (offered[0]?.value ?? "") : "");
  const [bank, setBank] = useState<string | null>(null);
  const banks = useBankChoices(country);
  const errs = { ...useBankErrors(banks.error), ...useBankErrors(connect.error) };
  const days = banks.data?.find((b) => b.name === bank)?.days;
  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        if (!bank) return;
        connect.mutate(
          { bank, country, language: locale },
          {
            onSuccess: (r) => goToSignIn(r.url),
            onError: (err) => {
              if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
            },
          },
        );
      }}
    >
      <p className="m-0 text-xs text-muted">{t("chooseIntro")}</p>
      <Select
        label={t("country")}
        required
        allowDeselect={false}
        value={country || null}
        data={offered}
        error={errs.country}
        onChange={(c) => {
          setCountry(c ?? "");
          setBank(null);
        }}
      />
      <Select
        label={t("bank")}
        required
        allowDeselect={false}
        // The country is asked just above, and a country without a bank is said under it.
        data-reason-shown
        disabled={!banks.data?.length}
        placeholder={banks.isFetching ? t("loading") : undefined}
        value={bank}
        data={(banks.data ?? []).map((b) => ({ value: b.name, label: b.name }))}
        error={errs.bank}
        onChange={setBank}
      />
      {banks.data?.length === 0 && <Notice tone="warn">{t("noBank")}</Notice>}
      {errs.key && <Notice role="alert">{errs.key}</Notice>}
      {days !== undefined && <p className="m-0 text-xs text-muted">{t("days", { count: days })}</p>}
      <FormActions onCancel={onClose}>
        <SubmitButton loading={connect.isPending || connect.isSuccess} disabled={!bank}>
          {t("go")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
