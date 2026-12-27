"use client";

import { Button, SegmentedControl, TextInput } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { IconSearch } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { DateField } from "@/components/DateField";
import { Notice } from "@/components/Notice";
import { useBankLines, type BankAccount, type BankFilter, type BankLine } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { Select } from "../../Select";
import { Card, Empty, ListSkeleton } from "../ui";
import { accountName, useMoney } from "./words";

/** What the assistant reads, for the person to see it too. */
export function BankLines({ accounts }: { accounts: BankAccount[] }) {
  const t = useTranslations("bank.lines");
  const tc = useTranslations();
  const [words, setWords] = useState("");
  const [q] = useDebouncedValue(words.trim(), 250);
  const [rest, setRest] = useState<Omit<BankFilter, "q">>({ account: null, way: null, from: "", to: "" });
  const found = useBankLines({ q, ...rest });
  const lines = found.data?.pages.flatMap((p) => p.lines) ?? [];
  const names = new Map(accounts.map((a) => [a.id, accountName(a)]));
  return (
    <Card id="bank-lines" title={t("title")} intro={t("intro")}>
      <TextInput
        type="search"
        aria-label={t("field")}
        placeholder={t("field")}
        leftSection={<IconSearch size={16} aria-hidden="true" />}
        value={words}
        maxLength={200}
        onChange={(e) => setWords(e.currentTarget.value)}
      />
      <div className="grid gap-3 sm:grid-cols-3">
        <Select
          label={t("account")}
          placeholder={t("allAccounts")}
          clearable
          value={rest.account}
          data={accounts.map((a) => ({ value: a.id, label: accountName(a), hint: a.currency }))}
          onChange={(account) => setRest({ ...rest, account })}
        />
        <DateField
          label={t("from")}
          clearable
          value={rest.from}
          onChange={(from) => setRest({ ...rest, from })}
        />
        <DateField label={t("to")} clearable value={rest.to} onChange={(to) => setRest({ ...rest, to })} />
      </div>
      <SegmentedControl
        aria-label={t("way")}
        value={rest.way ?? "all"}
        data={(["all", "out", "in"] as const).map((v) => ({ value: v, label: t(`ways.${v}`) }))}
        onChange={(v) => setRest({ ...rest, way: v === "out" || v === "in" ? v : null })}
      />
      {found.error ? (
        <Notice role="alert">{errorMessage(found.error, tc)}</Notice>
      ) : !found.data ? (
        <ListSkeleton rows={3} />
      ) : !lines.length ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <>
          <ul className="m-0 flex list-none flex-col p-0" aria-label={t("title")}>
            {lines.map((l) => (
              <Row key={l.id} line={l} account={accounts.length > 1 ? names.get(l.account_id) : undefined} />
            ))}
          </ul>
          {found.hasNextPage && (
            <Button
              size="xs"
              variant="default"
              className="self-center"
              loading={found.isFetchingNextPage}
              onClick={() => found.fetchNextPage()}
            >
              {t("more")}
            </Button>
          )}
        </>
      )}
    </Card>
  );
}

function Row({ line: l, account }: { line: BankLine; account?: string }) {
  const t = useTranslations("bank.lines");
  const { money, day } = useMoney();
  const about = [day(l.day), l.who && l.what, account, l.pending && t("pending")];
  return (
    <li className="flex items-start justify-between gap-3 border-0 border-b border-solid border-line py-2 last:border-b-0">
      <div className="min-w-0">
        <span className="block truncate text-[13px]">{l.who ?? l.what ?? t("noText")}</span>
        <small className="block text-[11px] text-muted">{about.filter(Boolean).join(" · ")}</small>
      </div>
      <b className="shrink-0 text-[13px] font-medium tabular-nums">{money(l.amount, l.currency)}</b>
    </li>
  );
}
