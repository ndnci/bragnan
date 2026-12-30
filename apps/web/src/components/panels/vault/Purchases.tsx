"use client";

import { ActionIcon, Button, TextInput, Tooltip } from "@mantine/core";
import { IconPlus, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState } from "react";
import {
  useCreatePurchaseRule,
  useDeletePurchaseRule,
  usePurchaseRules,
  usePurchases,
  type PurchaseAttempt,
  type PurchaseRule,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { useSure } from "@/lib/useSure";
import { InfoBadge } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { useNotify } from "../ui";
import { CurrencySelect } from "../../CurrencySelect";
import { DateField } from "../../DateField";
import { CardIssuersSection } from "./CardIssuers";
import { CardLimitsSection } from "./CardLimits";

/**
 * Purchase rules and the record of purchases (ADR-0054): the payments the assistant may make
 * without asking, written here only, and every payment it tried.
 */
export function Purchases() {
  const t = useTranslations("vault.purchases");
  const rules = usePurchaseRules();
  const attempts = usePurchases();
  const list = rules.data ?? [];
  const [adding, setAdding] = useState(false);
  const tried = attempts.data ?? [];
  return (
    <div className="flex flex-col gap-6">
      <CardIssuersSection />
      <section className="flex flex-col gap-3" aria-labelledby="vault-purchase-rules">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <h3 id="vault-purchase-rules" className="m-0 text-base font-semibold text-ink">
            {t("rulesTitle")}
          </h3>
          <Button
            size="xs"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            onClick={() => setAdding(true)}
          >
            {t("newRule")}
          </Button>
        </div>
        <p className="m-0 text-sm text-muted">{t("rulesHelp")}</p>
        {rules.isSuccess && list.length === 0 && <p className="m-0 text-sm text-muted">{t("noRules")}</p>}
        {list.length > 0 && (
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("rulesTitle")}>
            {list.map((r) => (
              <li key={r.id}>
                <RuleRow rule={r} />
              </li>
            ))}
          </ul>
        )}
        <FormModal opened={adding} onClose={() => setAdding(false)} title={t("newRule")}>
          <RuleForm onDone={() => setAdding(false)} />
        </FormModal>
      </section>
      <CardLimitsSection />
      <section className="flex flex-col gap-3" aria-labelledby="vault-purchases">
        <h3 id="vault-purchases" className="m-0 text-base font-semibold text-ink">
          {t("historyTitle")}
        </h3>
        <p className="m-0 text-sm text-muted">{t("historyHelp")}</p>
        {attempts.isSuccess && tried.length === 0 && (
          <p className="m-0 text-sm text-muted">{t("noPurchases")}</p>
        )}
        {tried.length > 0 && (
          <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("historyTitle")}>
            {tried.map((a) => (
              <li key={a.id}>
                <AttemptRow attempt={a} />
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

function RuleRow({ rule }: { rule: PurchaseRule }) {
  const t = useTranslations("vault.purchases");
  const format = useFormatter();
  const notify = useNotify();
  const sure = useSure();
  const remove = useDeletePurchaseRule();
  const expired = rule.expires_at != null && new Date(rule.expires_at) <= new Date();
  return (
    <div className="flex items-start justify-between gap-3 rounded-xl border border-line bg-bg px-3 py-2">
      <div className="flex min-w-0 flex-col gap-1">
        <span className="truncate text-sm text-ink">
          {t("ruleLine", { merchant: rule.merchant, amount: rule.max_amount, currency: rule.currency })}
        </span>
        <span className="text-xs text-muted">
          {[
            rule.product ? t("product", { product: rule.product }) : t("anyProduct"),
            rule.monthly_cap
              ? t("cap", { spent: rule.spent_this_month, cap: rule.monthly_cap, currency: rule.currency })
              : t("spent", { spent: rule.spent_this_month, currency: rule.currency }),
            rule.expires_at
              ? t("until", { date: format.dateTime(new Date(rule.expires_at), { dateStyle: "medium" }) })
              : null,
          ]
            .filter(Boolean)
            .join(" · ")}
        </span>
      </div>
      <span className="flex shrink-0 items-center gap-2">
        {expired && (
          <InfoBadge info={t("expiredInfo")} size="xs" color="red" variant="light">
            {t("expired")}
          </InfoBadge>
        )}
        <Tooltip label={t("delete")}>
          <ActionIcon
            variant="subtle"
            size="sm"
            aria-label={t("deleteRule", { merchant: rule.merchant })}
            data-does={t("delete")}
            loading={remove.isPending}
            onClick={() =>
              void sure("purchaseRule", { merchant: rule.merchant }, () =>
                remove.mutate(rule.id, { onError: notify.error }),
              )
            }
          >
            <IconTrash size={14} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      </span>
    </div>
  );
}

function RuleForm({ onDone }: { onDone: () => void }) {
  const t = useTranslations("vault.purchases");
  const tc = useTranslations();
  const notify = useNotify();
  const create = useCreatePurchaseRule();
  const empty = { merchant: "", product: "", max_amount: "", currency: "EUR", monthly_cap: "", expires: "" };
  const [form, setForm] = useState(empty);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const set = (k: keyof typeof empty) => (e: React.ChangeEvent<HTMLInputElement>) => {
    const v = e.currentTarget.value;
    setForm((f) => ({ ...f, [k]: v }));
  };
  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    setErrors({});
    create.mutate(
      {
        merchant: form.merchant,
        product: form.product.trim() || null,
        max_amount: form.max_amount,
        currency: form.currency,
        monthly_cap: form.monthly_cap.trim() || null,
        expires_at: form.expires ? new Date(`${form.expires}T23:59:59`).toISOString() : null,
      },
      {
        onSuccess: () => {
          notify.saved();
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
    <form onSubmit={submit} className="flex flex-col gap-3" aria-label={t("newRule")}>
      <div className="grid gap-3 sm:grid-cols-2">
        <TextInput
          required
          data-autofocus
          label={t("merchant")}
          description={t("merchantHelp")}
          placeholder="shop.example"
          value={form.merchant}
          onChange={set("merchant")}
          error={errors.merchant}
        />
        <TextInput
          label={t("productLabel")}
          description={t("productHelp")}
          value={form.product}
          onChange={set("product")}
          error={errors.product}
        />
        <div className="grid grid-cols-[1fr_88px] gap-3">
          <TextInput
            required
            inputMode="decimal"
            label={t("maxAmount")}
            value={form.max_amount}
            onChange={set("max_amount")}
            error={errors.max_amount}
          />
          <CurrencySelect
            required
            label={t("currency")}
            value={form.currency}
            onChange={(currency) => setForm((f) => ({ ...f, currency }))}
            error={errors.currency}
          />
        </div>
        <TextInput
          inputMode="decimal"
          label={t("monthlyCap")}
          description={t("monthlyCapHelp")}
          value={form.monthly_cap}
          onChange={set("monthly_cap")}
          error={errors.monthly_cap}
        />
        <DateField
          label={t("expires")}
          value={form.expires}
          clearable
          onChange={(expires) => setForm((f) => ({ ...f, expires }))}
          error={errors.expires_at}
        />
      </div>
      <FormActions onCancel={onDone}>
        <Button type="submit" loading={create.isPending}>
          {t("add")}
        </Button>
      </FormActions>
    </form>
  );
}

const STATUS_COLORS: Record<string, string> = {
  asked: "yellow",
  approved: "blue",
  submitted: "green",
  bank_confirmation: "violet",
  failed: "red",
};

function AttemptRow({ attempt: a }: { attempt: PurchaseAttempt }) {
  const t = useTranslations("vault.purchases");
  const format = useFormatter();
  // An asked payment shows the person's answer once they gave one.
  const status =
    a.status === "asked" && a.approval && a.approval !== "pending" && a.approval !== "approved"
      ? a.approval
      : a.status;
  return (
    <div className="flex items-start justify-between gap-3 rounded-xl border border-line bg-bg px-3 py-2">
      <div className="flex min-w-0 flex-col gap-1">
        <span className="truncate text-sm text-ink">
          {t("attemptLine", { amount: a.amount, currency: a.currency, merchant: a.merchant })}
        </span>
        <span className="truncate text-xs text-muted">
          {[
            a.product,
            a.reason === "card_limit"
              ? t("overCardLimit")
              : a.by_rule
                ? a.rule_id
                  ? t("byRule")
                  : t("byRemovedRule")
                : t("byYou"),
            format.dateTime(new Date(a.created_at), { dateStyle: "medium", timeStyle: "short" }),
          ].join(" · ")}
        </span>
      </div>
      <InfoBadge
        info={t(`statusInfo.${status}`)}
        size="xs"
        variant="light"
        color={STATUS_COLORS[status] ?? "gray"}
        className="shrink-0"
      >
        {t(`status.${status}`)}
      </InfoBadge>
    </div>
  );
}
