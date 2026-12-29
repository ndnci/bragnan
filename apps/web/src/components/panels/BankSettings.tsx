"use client";

import { Button, FileButton, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconBuildingBank, IconFileText, IconLink, type Icon } from "@tabler/icons-react";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useState } from "react";
import { ApiError } from "@bragnan/sdk";
import { confirmAction } from "@/components/Confirm";
import {
  goToSignIn,
  useBank,
  useConnectBank,
  useForgetBankKey,
  useLookAtStatement,
  useRemoveBankSource,
  useRenameBankSource,
  useSyncBankSource,
  type BankAccount,
  type BankSource,
  type Statement,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useRelativeTime } from "@/lib/time";
import { DisabledReason, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { EuropeanBank } from "./bank/EuropeanBank";
import { BankLines } from "./bank/Lines";
import { SimplefinForm } from "./bank/SimplefinForm";
import { StatementForm } from "./bank/StatementForm";
import { accountName, useBankProblem, useMoney } from "./bank/words";
import { Card, Empty, ListSkeleton, useNotify } from "./ui";

const icons: Record<string, Icon> = {
  simplefin: IconLink,
  enable: IconBuildingBank,
  file: IconFileText,
};

/** What banks let people save; some systems know no type for these. */
const STATEMENTS = ".csv,.tsv,.txt,.ofx,.qfx,.qbo,.xml,text/csv,application/x-ofx,application/xml,text/xml";

/** A file that was looked at, before it is kept. */
interface Given {
  file: File;
  statement: Statement;
  source?: BankSource;
}

type Open = { what: "enable" } | { what: "simplefin"; source?: BankSource } | null;

/** My Bragnan, Bank (ADR-0216): the accounts the assistant may read, and what is in them. */
export function BankSettings() {
  const t = useTranslations("bank");
  const tf = useTranslations("features");
  const tc = useTranslations();
  const locale = useLocale();
  const { data, isLoading, error, refetch } = useBank();
  const notify = useNotify();
  const look = useLookAtStatement();
  const connect = useConnectBank();
  const [open, setOpen] = useState<Open>(null);
  const [given, setGiven] = useState<Given | null>(null);
  const [renaming, setRenaming] = useState<BankSource | null>(null);
  const off = data ? !data.on : false;
  const give = (file: File | null, source?: BankSource) => {
    if (!file) return;
    look.mutate(
      { file },
      { onSuccess: (s) => setGiven({ file, statement: s, source }), onError: notify.error },
    );
  };
  const allowAgain = (s: BankSource) => {
    if (s.kind === "simplefin") return setOpen({ what: "simplefin", source: s });
    connect.mutate(
      { source_id: s.id, language: locale },
      { onSuccess: (r) => goToSignIn(r.url), onError: notify.error },
    );
  };

  return (
    <div className="flex flex-col gap-4">
      <Card
        id="bank-accounts"
        title={t("title")}
        badge={
          <InfoBadge info={tf("experimentalInfo")} size="sm" variant="light" color="accent">
            {tf("experimental")}
          </InfoBadge>
        }
        intro={t("intro")}
        actions={
          <>
            <DisabledReason reason={off ? t("offShort") : null}>
              <Button
                size="xs"
                variant="default"
                leftSection={<IconBuildingBank size={14} aria-hidden="true" />}
                disabled={off || !data}
                onClick={() => setOpen({ what: "enable" })}
              >
                {t("add.enable")}
              </Button>
            </DisabledReason>
            <DisabledReason reason={off ? t("offShort") : null}>
              <Button
                size="xs"
                variant="default"
                leftSection={<IconLink size={14} aria-hidden="true" />}
                disabled={off || !data}
                onClick={() => setOpen({ what: "simplefin" })}
              >
                {t("add.simplefin")}
              </Button>
            </DisabledReason>
            <DisabledReason reason={off ? t("offShort") : null}>
              <FileButton accept={STATEMENTS} disabled={off || !data} onChange={(f) => give(f)}>
                {(props) => (
                  <Button
                    {...props}
                    size="xs"
                    variant="default"
                    leftSection={<IconFileText size={14} aria-hidden="true" />}
                    disabled={off || !data}
                    loading={look.isPending}
                  >
                    {t("add.file")}
                  </Button>
                )}
              </FileButton>
            </DisabledReason>
          </>
        }
      >
        {off && <Alert color="yellow">{t("off")}</Alert>}
        {isLoading ? (
          <ListSkeleton rows={2} />
        ) : error ? (
          <div className="flex items-center gap-3 text-sm">
            {errorMessage(error, tc)}
            <Button size="xs" variant="default" onClick={() => refetch()}>
              {tc("common.retry")}
            </Button>
          </div>
        ) : !data?.sources.length ? (
          <Empty>{t("empty")}</Empty>
        ) : (
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
            {data.sources.map((s) => (
              <SourceRow
                key={s.id}
                source={s}
                accounts={data.accounts.filter((a) => a.source_id === s.id)}
                off={off}
                leaving={connect.isPending && connect.variables?.source_id === s.id}
                onAllow={() => allowAgain(s)}
                onFile={(f) => give(f, s)}
                onRename={() => setRenaming(s)}
              />
            ))}
          </ul>
        )}
        {data?.key && <KeyRow id={data.key.application_id} />}
      </Card>
      {Boolean(data?.accounts.length) && <BankLines accounts={data?.accounts ?? []} />}
      <FormModal opened={open?.what === "enable"} onClose={() => setOpen(null)} title={t("enable.title")}>
        {data && <EuropeanBank bank={data} onClose={() => setOpen(null)} />}
      </FormModal>
      <FormModal
        opened={open?.what === "simplefin"}
        onClose={() => setOpen(null)}
        title={t("simplefin.title")}
      >
        {data && (
          <SimplefinForm
            site={data.simplefin_site}
            source={open?.what === "simplefin" ? open.source : undefined}
            onClose={() => setOpen(null)}
          />
        )}
      </FormModal>
      <FormModal opened={given !== null} onClose={() => setGiven(null)} title={t("file.title")} size="xl">
        {given && <StatementForm {...given} onClose={() => setGiven(null)} />}
      </FormModal>
      {renaming && <Rename key={renaming.id} source={renaming} onClose={() => setRenaming(null)} />}
    </div>
  );
}

function SourceRow({
  source: s,
  accounts,
  off,
  leaving,
  onAllow,
  onFile,
  onRename,
}: {
  source: BankSource;
  accounts: BankAccount[];
  off: boolean;
  leaving: boolean;
  onAllow: () => void;
  onFile: (file: File | null) => void;
  onRename: () => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("bank");
  const format = useFormatter();
  const ago = useRelativeTime();
  const notify = useNotify();
  const sync = useSyncBankSource();
  const remove = useRemoveBankSource();
  const problem = useBankProblem();
  const Mark = icons[s.kind] ?? IconBuildingBank;
  const isFile = s.kind === "file";
  const state = isFile
    ? "file"
    : s.reading
      ? "reading"
      : s.status === "ok" || s.status === "waiting"
        ? s.status
        : "error";
  const allowAgain = ["needs_sign_in", "auth_failed", "no_accounts", "waiting"].includes(s.status);
  const colors = { file: "gray", reading: "blue", ok: "accent", waiting: "yellow", error: "red" } as const;
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex items-start gap-3">
        <Mark size={20} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <b className="block truncate text-[13px] font-medium">{s.label}</b>
          <small className="block text-[11px] text-muted">
            {[
              t(`kinds.${s.kind}`),
              s.bank !== s.label && s.bank,
              s.synced_at && t(isFile ? "given" : "read", { date: ago(s.synced_at) }),
              !isFile &&
                s.valid_until &&
                t("until", { date: format.dateTime(new Date(s.valid_until), { dateStyle: "medium" }) }),
            ]
              .filter(Boolean)
              .join(" · ")}
          </small>
        </div>
        <InfoBadge info={t(`statusInfo.${state}`)} variant="light" color={colors[state]}>
          {t(`status.${state}`)}
        </InfoBadge>
      </div>
      {accounts.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-1 p-0" aria-label={t("accountsOf", { name: s.label })}>
          {accounts.map((a) => (
            <AccountLine key={a.id} account={a} />
          ))}
        </ul>
      )}
      {state === "error" && (
        <Alert color="red" p="xs">
          {problem(s.status)}
          {s.given_up && !allowAgain && ` ${t("givenUp")}`}
        </Alert>
      )}
      <div className="flex flex-wrap gap-2">
        {allowAgain && !isFile && (
          <DisabledReason info={tips("bank.allow")} reason={off ? t("offShort") : null}>
            <Button size="xs" disabled={off} loading={leaving} onClick={onAllow}>
              {t(s.status === "waiting" ? "goToBank" : "allowAgain")}
            </Button>
          </DisabledReason>
        )}
        {isFile ? (
          <DisabledReason reason={off ? t("offShort") : null}>
            <FileButton accept={STATEMENTS} disabled={off} onChange={onFile}>
              {(props) => (
                <Button {...props} size="xs" variant="default" disabled={off}>
                  {t("nextFile")}
                </Button>
              )}
            </FileButton>
          </DisabledReason>
        ) : (
          s.status !== "waiting" && (
            <DisabledReason info={tips("bank.sync")} reason={off ? t("offShort") : null}>
              <Button
                size="xs"
                variant="default"
                disabled={off || s.reading}
                loading={sync.isPending}
                onClick={() =>
                  sync.mutate(s.id, {
                    onSuccess: (r) =>
                      r.status === "ok" ? notify.saved(t("readNow")) : notify.warn(problem(r.status)),
                    onError: notify.error,
                  })
                }
              >
                {t("syncNow")}
              </Button>
            </DisabledReason>
          )
        )}
        <Button size="xs" variant="default" onClick={onRename}>
          {t("rename")}
        </Button>
        <Button
          size="xs"
          variant="subtle"
          color="red"
          loading={remove.isPending}
          onClick={async () => {
            const message = t(isFile ? "removeFileConfirm" : "removeConfirm", { name: s.label });
            if (await confirmAction({ message, confirmLabel: t("remove") }))
              remove.mutate(s.id, { onError: notify.error });
          }}
        >
          {t("remove")}
        </Button>
      </div>
    </li>
  );
}

function AccountLine({ account: a }: { account: BankAccount }) {
  const t = useTranslations("bank");
  const { money, day } = useMoney();
  return (
    <li className="flex items-baseline justify-between gap-3 text-[13px]">
      <span className="min-w-0 truncate">
        {accountName(a)}
        <small className="text-[11px] text-muted"> · {t("lineCount", { count: a.lines })}</small>
      </span>
      {a.balance && (
        <span className="shrink-0 text-end">
          <b className="font-medium tabular-nums">{money(a.balance, a.currency)}</b>
          {a.balance_on && <small className="text-[11px] text-muted"> · {day(a.balance_on)}</small>}
        </span>
      )}
    </li>
  );
}

/** The person's own key of Enable Banking: what it is called there, and the button that forgets it. */
function KeyRow({ id }: { id: string }) {
  const t = useTranslations("bank");
  const notify = useNotify();
  const forget = useForgetBankKey();
  return (
    <div className="flex flex-wrap items-center gap-3 rounded-xl border border-line p-3 text-xs text-muted">
      <p className="m-0 min-w-0 flex-[1_1_240px] break-words">{t("key.saved", { id })}</p>
      <Button
        size="xs"
        variant="subtle"
        color="red"
        loading={forget.isPending}
        onClick={async () => {
          if (await confirmAction({ message: t("key.forgetConfirm"), confirmLabel: t("key.forget") }))
            forget.mutate(undefined, { onError: notify.error });
        }}
      >
        {t("key.forget")}
      </Button>
    </div>
  );
}

function Rename({ source: s, onClose }: { source: BankSource; onClose: () => void }) {
  const t = useTranslations("bank");
  const tc = useTranslations();
  const notify = useNotify();
  const rename = useRenameBankSource();
  const errs = fieldErrors(rename.error, tc);
  const [label, setLabel] = useState(s.label);
  return (
    <FormModal opened onClose={onClose} title={t("renameTitle", { name: s.label })}>
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          rename.mutate(
            { id: s.id, label: label.trim() },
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
          description={t("labelHint")}
          required
          maxLength={80}
          value={label}
          error={errs.label}
          onChange={(e) => setLabel(e.currentTarget.value)}
        />
        <FormActions onCancel={onClose}>
          <SubmitButton
            loading={rename.isPending}
            disabled={!label.trim() || label.trim() === s.label}
            reason={label.trim() ? tc("common.nothingChanged") : undefined}
          >
            {tc("common.save")}
          </SubmitButton>
        </FormActions>
      </form>
    </FormModal>
  );
}
