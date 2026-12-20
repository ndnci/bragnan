"use client";

import { Button, Progress, TextInput } from "@mantine/core";
import { IconAdjustmentsDollar } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  useCardLimits,
  useSetCardLimits,
  useVaultItems,
  type CardLimits as Limits,
  type CardLimitsInput,
  type VaultItem,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { FormActions, FormModal } from "../../FormModal";
import { useNotify } from "../ui";
import { cardLabel, KindIcon, VIRTUAL_CARD_TAG } from "./kinds";

const PERIODS = ["payment", "day", "week", "month", "total"] as const;
type Period = (typeof PERIODS)[number];

/**
 * Spending limits per card (ADR-0054): what the assistant may pay with each of the person's
 * saved cards, per payment, day, week, month or in all. Over one, a payment is refused, never
 * asked. Written here only.
 */
export function CardLimitsSection() {
  const t = useTranslations("vault.purchases.cards");
  const cards = useVaultItems({ kind: "card" });
  const limits = useCardLimits();
  // Limits are set by the card's owner: a card shared with the person is bound by its owner's.
  // A virtual card (ADR-0079) is limited to its purchase by its issuer: it has no limits here.
  const own = (cards.data ?? []).filter((c) => !c.shared_with_me && !c.tags.includes(VIRTUAL_CARD_TAG));
  const [editing, setEditing] = useState<VaultItem | null>(null);
  const of = (id: string) => limits.data?.find((l) => l.card_id === id);
  return (
    <section className="flex flex-col gap-3" aria-labelledby="vault-card-limits">
      <h3 id="vault-card-limits" className="m-0 text-base font-semibold text-ink">
        {t("title")}
      </h3>
      <p className="m-0 text-sm text-muted">{t("help")}</p>
      {cards.isSuccess && own.length === 0 && <p className="m-0 text-sm text-muted">{t("noCards")}</p>}
      {own.length > 0 && (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {own.map((c) => (
            <li key={c.id}>
              <CardRow card={c} limits={of(c.id)} onEdit={() => setEditing(c)} />
            </li>
          ))}
        </ul>
      )}
      <FormModal
        opened={editing !== null}
        onClose={() => setEditing(null)}
        title={editing ? t("editTitle", { card: editing.name }) : ""}
        size="md"
      >
        {editing && <LimitsForm card={editing} limits={of(editing.id)} onDone={() => setEditing(null)} />}
      </FormModal>
    </section>
  );
}

function useCardName(card: VaultItem): string {
  const tv = useTranslations("vault");
  return cardLabel(card.card, tv(`brands.${card.card?.brand ?? "card"}`)) ?? card.name;
}

function CardRow({ card, limits, onEdit }: { card: VaultItem; limits?: Limits; onEdit: () => void }) {
  const t = useTranslations("vault.purchases.cards");
  const label = useCardName(card);
  const set = limits?.limits ?? [];
  return (
    <div className="flex flex-col gap-2 rounded-xl border border-line bg-bg px-3 py-2">
      <div className="flex items-center justify-between gap-3">
        <span className="flex min-w-0 items-center gap-2">
          <span className="shrink-0 text-accent">
            <KindIcon kind="card" network={card.card?.brand} />
          </span>
          <span className="flex min-w-0 flex-col">
            <span className="truncate text-sm text-ink">{card.name}</span>
            <span className="truncate text-xs text-muted">{label}</span>
          </span>
        </span>
        <Button
          size="xs"
          variant="light"
          className="shrink-0"
          leftSection={<IconAdjustmentsDollar size={14} aria-hidden="true" />}
          aria-label={t("editFor", { card: card.name })}
          onClick={onEdit}
        >
          {set.length > 0 ? t("edit") : t("set")}
        </Button>
      </div>
      {set.length === 0 ? (
        <span className="text-xs text-muted">{t("none")}</span>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("limitsOf", { card: card.name })}>
          {set.map((l) => (
            <li key={l.period} className="flex flex-col gap-1">
              {l.spent == null ? (
                <span className="text-xs text-ink">
                  {t("perPayment", { amount: l.amount, currency: limits?.currency ?? "" })}
                </span>
              ) : (
                <>
                  <span className="flex justify-between gap-2 text-xs">
                    <span className="text-ink">{t(`period.${l.period as Period}`)}</span>
                    <span className="text-muted">
                      {t("used", { spent: l.spent, amount: l.amount, currency: limits?.currency ?? "" })}
                    </span>
                  </span>
                  <Progress
                    value={Math.min(100, (Number(l.spent) / Number(l.amount)) * 100)}
                    color={Number(l.spent) >= Number(l.amount) ? "red" : "accent"}
                    size="sm"
                    aria-label={t("usedLabel", { period: t(`period.${l.period as Period}`) })}
                  />
                </>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function LimitsForm({ card, limits, onDone }: { card: VaultItem; limits?: Limits; onDone: () => void }) {
  const t = useTranslations("vault.purchases.cards");
  const tc = useTranslations();
  const notify = useNotify();
  const save = useSetCardLimits();
  const initial = Object.fromEntries(
    PERIODS.map((p) => [p, limits?.limits.find((l) => l.period === p)?.amount ?? ""]),
  ) as Record<Period, string>;
  const [amounts, setAmounts] = useState(initial);
  const [currency, setCurrency] = useState(limits?.currency ?? "EUR");
  const [errors, setErrors] = useState<Record<string, string>>({});
  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    setErrors({});
    const body: CardLimitsInput = { currency };
    for (const p of PERIODS) {
      const v = amounts[p].trim();
      if (v) body[p] = v;
    }
    save.mutate(
      { id: card.id, body },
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
    <form onSubmit={submit} className="flex flex-col gap-3" aria-label={t("editTitle", { card: card.name })}>
      <p className="m-0 text-sm text-muted">{t("formHelp")}</p>
      <TextInput
        required
        label={t("currency")}
        maxLength={3}
        className="w-28"
        value={currency}
        onChange={(e) => setCurrency(e.currentTarget.value)}
        error={errors.currency}
      />
      <div className="grid gap-3 sm:grid-cols-2">
        {PERIODS.map((p, i) => (
          <TextInput
            key={p}
            data-autofocus={i === 0 ? true : undefined}
            inputMode="decimal"
            label={t(`field.${p}`)}
            description={t(`fieldHelp.${p}`)}
            placeholder={t("noLimit")}
            value={amounts[p]}
            onChange={(e) => {
              const v = e.currentTarget.value;
              setAmounts((a) => ({ ...a, [p]: v }));
            }}
            error={errors[p]}
          />
        ))}
      </div>
      <FormActions onCancel={onDone}>
        <Button type="submit" loading={save.isPending}>
          {t("save")}
        </Button>
      </FormActions>
    </form>
  );
}
