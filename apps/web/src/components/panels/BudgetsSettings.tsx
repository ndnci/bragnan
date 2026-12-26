"use client";

import { ActionIcon, Button, NumberInput, Progress, Switch, TextInput, Tooltip } from "@mantine/core";
import { IconPlus, IconTrash } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import {
  useAddPrice,
  useBudgets,
  useCreateBudget,
  useDeleteBudget,
  useDeletePrice,
  useMe,
  usePrices,
  useProviderName,
  useProviders,
  useSetCurrency,
  useUpdateBudget,
  useUsage,
} from "@/lib/api";
import type { Schemas } from "@bragnan/sdk";
import { useCan } from "@/lib/access";
import { fieldErrors } from "@/lib/errors";
import { openRequestLimits } from "@/lib/showCard";
import { useSure } from "@/lib/useSure";
import { formatMoney, formatPrice, toMicros } from "@bragnan/client/money";
import { ProviderMark } from "../ProviderMark";
import { DisabledReason, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { useWorkspaceLabel } from "../WorkspaceIcon";
import { Card, Empty, PanelSkeleton, useNotify } from "./ui";
import { DateField } from "../DateField";
import { Select } from "../Select";
import { CurrencySelect } from "../CurrencySelect";
import { ModelSelect } from "../ModelSelect";

const PERIODS = ["day", "week", "month", "total"] as const;

/** What models that create are billed by, apart from tokens (`crates/agent/src/usage.rs`). */
const UNITS = ["image", "second", "file", "thousand_characters"] as const;

/** Administration: the currency every price and limit on this instance is in (P-005). */
export function CurrencySettings() {
  const t = useTranslations("settings.budgets");
  const budgets = useBudgets();
  const setCurrency = useSetCurrency();
  const notify = useNotify();
  const [currency, setCurrencyInput] = useState<string | null>(null);
  if (!budgets.data) return <PanelSkeleton />;
  const cur = budgets.data.currency;
  return (
    <Card id="currency-title" title={t("currency")} intro={t("currencyHelp")}>
      <div className="flex flex-wrap items-end gap-2">
        <CurrencySelect
          className="w-64"
          size="xs"
          aria-label={t("currency")}
          value={currency ?? cur}
          onChange={setCurrencyInput}
        />
        <DisabledReason reason={!currency || currency === cur ? t("currencyNeeds") : null}>
          <Button
            size="xs"
            variant="default"
            disabled={!currency || currency === cur}
            loading={setCurrency.isPending}
            onClick={() =>
              currency &&
              setCurrency.mutate(currency, {
                onError: notify.error,
                onSuccess: () => {
                  setCurrencyInput(null);
                  notify.saved();
                },
              })
            }
          >
            {t("saveCurrency")}
          </Button>
        </DisabledReason>
      </div>
    </Card>
  );
}

/** My Bragnan → Usage & budgets: your limits, what you used, the prices of your own models (P-003, P-005, P-006). */
export function BudgetsSettings() {
  return (
    <div className="flex flex-col gap-4">
      <Budgets />
      <UsageTable />
      <Prices />
    </div>
  );
}

/** Administration → Limits and prices: limits on everyone, prices of the shared models, the currency. */
export function InstanceLimitsSettings() {
  return (
    <div className="flex flex-col gap-4">
      <Budgets everyone />
      <OneRequest />
      <Prices everyone />
      <CurrencySettings />
    </div>
  );
}

/** What one request may use is not an amount of money: it is set beside the models. */
function OneRequest() {
  const t = useTranslations("settings.budgets.oneRequest");
  const to = useTranslations("options.requests");
  const tt = useTranslations("settings.tabs");
  if (!useCan("models")) return null;
  return (
    <Card
      id="one-request"
      title={to("title")}
      intro={t("about", { tab: tt("providers") })}
      actions={
        <Button size="xs" variant="light" onClick={openRequestLimits}>
          {t("open")}
        </Button>
      }
    />
  );
}

function Budgets({ everyone = false }: { everyone?: boolean }) {
  const t = useTranslations("settings.budgets");
  const format = useFormatter();
  const budgets = useBudgets();
  const me = useMe();
  const sure = useSure();
  const del = useDeleteBudget();
  const update = useUpdateBudget();
  const notify = useNotify();
  const [adding, setAdding] = useState(false);

  if (!budgets.data || !me.data) return <PanelSkeleton />;
  const cur = budgets.data.currency;
  // Yours first; an administrator sees everyone's limits in Administration only.
  const shown = budgets.data.budgets.filter((b) => everyone || b.applies_to_you);
  const who = (b: (typeof shown)[number]) =>
    b.subject ?? (b.applies_to_you ? t(`scope.${b.scope}`) : t("someone"));

  return (
    <Card
      id="budgets-title"
      title={t("title")}
      intro={everyone ? t("everyoneIntro") : t("intro")}
      actions={
        <Button
          size="xs"
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          onClick={() => setAdding(true)}
        >
          {t("add")}
        </Button>
      }
    >
      {shown.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-3 p-0">
          {shown.map((b) => {
            const moneyPct = b.limit_micros ? (b.spent_micros / b.limit_micros) * 100 : null;
            const tokenPct = b.limit_tokens ? (b.spent_tokens / b.limit_tokens) * 100 : null;
            const pct = Math.max(moneyPct ?? 0, tokenPct ?? 0);
            const color = pct >= 100 ? "red" : pct >= b.alert_percent ? "yellow" : "accent";
            return (
              <li
                key={b.id}
                className="flex flex-col gap-2 rounded-xl border border-line px-3 py-2.5"
                data-testid="budget"
              >
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-medium">
                    {t("label", { scope: who(b), period: t(`period.${b.period}`) })}
                  </span>
                  <InfoBadge
                    info={b.hard_stop ? t("hardHelp") : t("softHelp")}
                    size="xs"
                    variant="light"
                    color={b.hard_stop ? "red" : "gray"}
                  >
                    {b.hard_stop ? t("hard") : t("soft")}
                  </InfoBadge>
                  {b.set_by_admin && (
                    <InfoBadge info={t("byAdminInfo")} size="xs" variant="outline" color="gray">
                      {t("byAdmin")}
                    </InfoBadge>
                  )}
                  {b.editable && (everyone || b.scope !== "instance") && (
                    <div className="ms-auto flex items-center gap-2">
                      <Switch
                        size="xs"
                        label={t("hardStop")}
                        checked={b.hard_stop}
                        disabled={update.isPending}
                        onChange={(e) =>
                          update.mutate(
                            { id: b.id, hard_stop: e.currentTarget.checked },
                            { onError: notify.error },
                          )
                        }
                      />
                      <Tooltip label={t("delete")}>
                        <ActionIcon
                          variant="subtle"
                          color="gray"
                          aria-label={t("delete")}
                          loading={del.isPending && del.variables === b.id}
                          onClick={() =>
                            void sure("budget", {}, () => del.mutate(b.id, { onError: notify.error }))
                          }
                        >
                          <IconTrash size={16} />
                        </ActionIcon>
                      </Tooltip>
                    </div>
                  )}
                </div>
                <Progress value={Math.min(pct, 100)} color={color} size="sm" aria-label={t("progress")} />
                <p className="m-0 text-xs text-muted">
                  {[
                    b.limit_micros != null &&
                      t("spentOf", {
                        spent: formatMoney(format, b.spent_micros, cur),
                        limit: formatMoney(format, b.limit_micros, cur),
                      }),
                    b.limit_tokens != null &&
                      t("tokensOf", {
                        spent: format.number(b.spent_tokens),
                        limit: format.number(b.limit_tokens),
                      }),
                    t("alertAt", { percent: b.alert_percent }),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </p>
              </li>
            );
          })}
        </ul>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("add")}>
        <NewBudget
          currency={cur}
          everyone={everyone}
          workspaces={me.data.workspaces}
          onDone={() => setAdding(false)}
        />
      </FormModal>
    </Card>
  );
}

function NewBudget({
  currency,
  everyone,
  workspaces,
  onDone,
}: {
  currency: string;
  everyone: boolean;
  workspaces: { id: string; name: string; role: string; kind: string; default_name: boolean }[];
  onDone: () => void;
}) {
  const t = useTranslations("settings.budgets");
  const label = useWorkspaceLabel();
  const tc = useTranslations();
  const create = useCreateBudget();
  const notify = useNotify();
  const [scope, setScope] = useState(everyone ? "instance" : "user");
  const [workspace, setWorkspace] = useState<string | null>(null);
  const [period, setPeriod] = useState("month");
  const [money, setMoney] = useState<string | number>("");
  const [tokens, setTokens] = useState<string | number>("");
  const [alert, setAlert] = useState<string | number>(80);
  const [hard, setHard] = useState(true);
  const errs = fieldErrors(create.error, tc);
  const managed = workspaces.filter((w) => w.role === "owner" || w.role === "admin");
  const scopes = [...(everyone ? ["instance"] : ["user", "agent"]), ...(managed.length ? ["workspace"] : [])];
  const moneyMicros = money === "" ? null : toMicros(money);
  const tokenLimit = tokens === "" ? null : Number(tokens);
  const valid = (moneyMicros || tokenLimit) && (scope !== "workspace" || workspace);

  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("add")}
      onSubmit={(e) => {
        e.preventDefault();
        create.mutate(
          {
            scope,
            workspace_id: scope === "workspace" ? workspace : null,
            period,
            limit_micros: moneyMicros,
            limit_tokens: tokenLimit,
            alert_percent: Number(alert) || 80,
            hard_stop: hard,
          },
          {
            onError: notify.error,
            onSuccess: () => {
              notify.saved();
              onDone();
            },
          },
        );
      }}
    >
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <Select
          label={t("scopeLabel")}
          value={scope}
          allowDeselect={false}
          onChange={(v) => v && setScope(v)}
          data={scopes.map((s) => ({ value: s, label: t(`scope.${s}`) }))}
        />
        {scope === "workspace" ? (
          <Select
            label={t("workspace")}
            value={workspace}
            onChange={setWorkspace}
            data={managed.map((w) => ({ value: w.id, label: label(w) }))}
          />
        ) : (
          <Select
            label={t("periodLabel")}
            value={period}
            allowDeselect={false}
            onChange={(v) => setPeriod(v ?? "month")}
            data={PERIODS.map((p) => ({ value: p, label: t(`period.${p}`) }))}
          />
        )}
        {scope === "workspace" && (
          <Select
            label={t("periodLabel")}
            value={period}
            allowDeselect={false}
            onChange={(v) => setPeriod(v ?? "month")}
            data={PERIODS.map((p) => ({ value: p, label: t(`period.${p}`) }))}
          />
        )}
        <NumberInput
          label={t("moneyLimit", { currency })}
          min={0}
          decimalScale={2}
          value={money}
          onChange={setMoney}
          error={errs.limit_micros}
        />
        <NumberInput
          label={t("tokenLimit")}
          min={0}
          allowDecimal={false}
          thousandSeparator=" "
          value={tokens}
          onChange={setTokens}
          error={errs.limit_tokens}
        />
        <NumberInput
          label={t("alertPercent")}
          min={1}
          max={100}
          suffix=" %"
          value={alert}
          onChange={setAlert}
          error={errs.alert_percent}
        />
      </div>
      <Switch
        label={t("hardStop")}
        description={hard ? t("hardHelp") : t("softHelp")}
        checked={hard}
        onChange={(e) => setHard(e.currentTarget.checked)}
      />
      <p className="m-0 text-xs text-muted">{t("limitHelp")}</p>
      <FormActions onCancel={onDone}>
        <SubmitButton
          disabled={!valid}
          reason={moneyMicros || tokenLimit ? undefined : t("needsAmount")}
          loading={create.isPending}
        >
          {t("create")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function UsageTable() {
  const t = useTranslations("settings.usage");
  const format = useFormatter();
  const usage = useUsage(30);
  const budgets = useBudgets();
  const totals = useMemo(() => {
    const rows = usage.data ?? [];
    return rows.reduce(
      (a, r) => ({
        calls: a.calls + r.calls,
        tokens: a.tokens + r.tokens_in + r.tokens_out,
        cost: a.cost + r.cost_micros,
        unpriced: a.unpriced + r.unpriced_calls,
        estimated: a.estimated + r.estimated_calls,
      }),
      { calls: 0, tokens: 0, cost: 0, unpriced: 0, estimated: 0 },
    );
  }, [usage.data]);
  if (!usage.data || !budgets.data) return <PanelSkeleton />;
  const cur = budgets.data.currency;

  return (
    <Card id="usage-title" title={t("title")} intro={t("intro")}>
      {usage.data.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <>
          <dl className="m-0 grid grid-cols-3 gap-3">
            {[
              [t("calls"), format.number(totals.calls)],
              [t("tokens"), format.number(totals.tokens)],
              [t("cost"), formatMoney(format, totals.cost, cur)],
            ].map(([k, v]) => (
              <div key={k} className="rounded-xl border border-line px-3 py-2">
                <dt className="text-[11px] text-muted">{k}</dt>
                <dd className="m-0 text-sm font-semibold tabular-nums">{v}</dd>
              </div>
            ))}
          </dl>
          <div className="overflow-x-auto">
            <table className="w-full border-collapse text-xs" data-testid="usage-table">
              <thead>
                <tr className="text-start text-muted">
                  <th className="py-1.5 pe-3 font-medium">{t("day")}</th>
                  <th className="py-1.5 pe-3 font-medium">{t("model")}</th>
                  <th className="py-1.5 pe-3 text-end font-medium">{t("calls")}</th>
                  <th className="py-1.5 pe-3 text-end font-medium">{t("tokens")}</th>
                  <th className="py-1.5 text-end font-medium">{t("cost")}</th>
                </tr>
              </thead>
              <tbody>
                {usage.data.map((r) => (
                  <tr key={`${r.day}-${r.model}`} className="border-t border-line">
                    <td className="py-1.5 pe-3 whitespace-nowrap">
                      {format.dateTime(new Date(`${r.day}T00:00:00Z`), {
                        day: "numeric",
                        month: "short",
                        timeZone: "UTC",
                      })}
                    </td>
                    <td className="max-w-[180px] truncate py-1.5 pe-3">{r.model}</td>
                    <td className="py-1.5 pe-3 text-end tabular-nums">{format.number(r.calls)}</td>
                    <td className="py-1.5 pe-3 text-end tabular-nums">
                      {format.number(r.tokens_in + r.tokens_out)}
                    </td>
                    <td className="py-1.5 text-end tabular-nums">
                      {r.unpriced_calls === r.calls ? t("unknown") : formatMoney(format, r.cost_micros, cur)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {(totals.unpriced > 0 || totals.estimated > 0) && (
            <p className="m-0 text-[11px] text-muted">
              {[
                totals.unpriced > 0 && t("unpricedNote", { count: totals.unpriced }),
                totals.estimated > 0 && t("estimatedNote", { count: totals.estimated }),
              ]
                .filter(Boolean)
                .join(" ")}
            </p>
          )}
        </>
      )}
    </Card>
  );
}

function Prices({ everyone = false }: { everyone?: boolean }) {
  const t = useTranslations("settings.prices");
  const format = useFormatter();
  const prices = usePrices();
  const providers = useProviders();
  const providerName = useProviderName();
  const budgets = useBudgets();
  const sure = useSure();
  const del = useDeletePrice();
  const notify = useNotify();
  const [adding, setAdding] = useState(false);

  if (!prices.data || !providers.data || !budgets.data) return <PanelSkeleton />;
  const cur = budgets.data.currency;
  const provider = (id: string) => providers.data.find((x) => x.id === id);
  const label = (id: string) => {
    const p = provider(id);
    return p ? providerName(p) : "—";
  };
  const priceText = (p: (typeof prices.data)[number]) => {
    const price = (micros: number) => formatPrice(format, micros, p.currency);
    const unit = UNITS.find((u) => u === p.unit);
    const byUnit = unit && p.per_unit != null ? t(`perUnit.${unit}`, { price: price(p.per_unit) }) : null;
    const tokens = [
      t("rates", { input: price(p.input_per_mtok), output: price(p.output_per_mtok) }),
      p.cached_input_per_mtok != null && t("cachedRate", { cached: price(p.cached_input_per_mtok) }),
      p.cache_write_per_mtok != null && t("cacheWriteRate", { rate: price(p.cache_write_per_mtok) }),
    ];
    const free = p.input_per_mtok === 0 && p.output_per_mtok === 0;
    return [byUnit, ...(byUnit && free ? [] : tokens)].filter(Boolean).join(" · ");
  };
  // Yours are set here, those of the shared models in Administration; you see both.
  const priced = providers.data.filter((p) => p.shared === everyone);
  const shown = everyone ? prices.data.filter((p) => provider(p.provider_id)?.shared) : prices.data;
  const nothingToPrice = everyone ? t("noSharedModel") : t("noOwnModel");

  return (
    <Card
      id="prices-title"
      title={everyone ? t("sharedTitle") : t("title")}
      intro={t("intro", { currency: cur })}
      actions={
        <DisabledReason reason={priced.length === 0 ? nothingToPrice : null}>
          <Button
            size="xs"
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            disabled={priced.length === 0}
            onClick={() => setAdding(true)}
          >
            {t("add")}
          </Button>
        </DisabledReason>
      }
    >
      {shown.length === 0 ? (
        <Empty>{t("none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0">
          {shown.map((p) => (
            <li
              key={p.id}
              className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-xl border border-line px-3 py-2"
              data-testid="price"
            >
              <span className="min-w-0 text-sm font-medium">
                {p.model} <span className="font-normal text-muted">· {label(p.provider_id)}</span>
              </span>
              <span className="text-xs text-muted tabular-nums">{priceText(p)}</span>
              <span className="text-xs text-muted">
                {t("since", { date: format.dateTime(new Date(p.effective_from), { dateStyle: "medium" }) })}
                {p.note && ` · ${p.note}`}
              </span>
              {provider(p.provider_id)?.shared === everyone && (
                <Tooltip label={t("delete", { model: p.model })}>
                  <ActionIcon
                    className="ms-auto"
                    variant="subtle"
                    color="gray"
                    aria-label={t("delete", { model: p.model })}
                    loading={del.isPending && del.variables === p.id}
                    onClick={() =>
                      void sure("price", { model: p.model }, () =>
                        del.mutate(p.id, { onError: notify.error }),
                      )
                    }
                  >
                    <IconTrash size={16} />
                  </ActionIcon>
                </Tooltip>
              )}
            </li>
          ))}
        </ul>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("add")}>
        <NewPrice currency={cur} providers={priced} onDone={() => setAdding(false)} />
      </FormModal>
    </Card>
  );
}

function NewPrice({
  currency: cur,
  providers,
  onDone,
}: {
  currency: string;
  providers: Schemas["ProviderDto"][];
  onDone: () => void;
}) {
  const t = useTranslations("settings.prices");
  const tc = useTranslations();
  const add = useAddPrice();
  const providerName = useProviderName();
  const notify = useNotify();
  const [provider, setProvider] = useState<string | null>(null);
  const [model, setModel] = useState("");
  const [unit, setUnit] = useState<(typeof UNITS)[number] | null>(null);
  const [perUnit, setPerUnit] = useState<string | number>("");
  const [input, setInput] = useState<string | number>("");
  const [output, setOutput] = useState<string | number>("");
  const [cached, setCached] = useState<string | number>("");
  const [cacheWrite, setCacheWrite] = useState<string | number>("");
  const [from, setFrom] = useState("");
  const [note, setNote] = useState("");
  const errs = fieldErrors(add.error, tc);
  // Billed by the image or the second: its tokens cost nothing.
  const inMicros = unit ? 0 : input === "" ? null : toMicros(input);
  const outMicros = unit ? 0 : output === "" ? null : toMicros(output);
  const unitMicros = unit && perUnit !== "" ? toMicros(perUnit) : null;
  const valid =
    provider && model.trim() && inMicros != null && outMicros != null && (!unit || unitMicros != null);

  return (
    <form
      className="flex flex-col gap-3"
      aria-label={t("add")}
      onSubmit={(e) => {
        e.preventDefault();
        if (!valid) return;
        add.mutate(
          {
            provider_id: provider,
            model: model.trim(),
            input_per_mtok: inMicros,
            output_per_mtok: outMicros,
            cached_input_per_mtok: unit || cached === "" ? null : toMicros(cached),
            cache_write_per_mtok: unit || cacheWrite === "" ? null : toMicros(cacheWrite),
            unit,
            per_unit: unitMicros,
            effective_from: from ? new Date(`${from}T00:00:00Z`).toISOString() : null,
            note: note.trim() || null,
          },
          {
            onError: notify.error,
            onSuccess: () => {
              notify.saved();
              onDone();
            },
          },
        );
      }}
    >
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <Select
          label={t("provider")}
          value={provider}
          onChange={(id) => {
            setProvider(id);
            setModel("");
          }}
          data={providers.map((p) => ({
            value: p.id,
            label: providerName(p),
            icon: <ProviderMark kind={p.kind} size={16} />,
          }))}
        />
        <ModelSelect
          label={t("model")}
          provider={providers.find((p) => p.id === provider)}
          value={model}
          onChange={setModel}
          error={errs.model}
        />
        <Select
          label={t("billedBy")}
          allowDeselect={false}
          value={unit ?? "tokens"}
          onChange={(v) => setUnit(UNITS.find((u) => u === v) ?? null)}
          data={[
            { value: "tokens", label: t("units.tokens") },
            ...UNITS.map((u) => ({ value: u, label: t(`units.${u}`) })),
          ]}
        />
        {unit ? (
          <NumberInput
            label={t("unitPrice", { currency: cur })}
            min={0}
            decimalScale={6}
            value={perUnit}
            onChange={setPerUnit}
            error={errs.per_unit ?? errs.unit}
          />
        ) : (
          <>
            <NumberInput
              label={t("input", { currency: cur })}
              min={0}
              decimalScale={6}
              value={input}
              onChange={setInput}
              error={errs.input_per_mtok}
            />
            <NumberInput
              label={t("output", { currency: cur })}
              min={0}
              decimalScale={6}
              value={output}
              onChange={setOutput}
              error={errs.output_per_mtok}
            />
            <NumberInput
              label={t("cached", { currency: cur })}
              min={0}
              decimalScale={6}
              value={cached}
              onChange={setCached}
              error={errs.cached_input_per_mtok}
            />
            <NumberInput
              label={t("cacheWrite", { currency: cur })}
              min={0}
              decimalScale={6}
              value={cacheWrite}
              onChange={setCacheWrite}
              error={errs.cache_write_per_mtok}
            />
          </>
        )}
        <DateField label={t("from")} value={from} clearable onChange={setFrom} error={errs.effective_from} />
        <TextInput
          label={t("note")}
          placeholder={t("notePlaceholder")}
          maxLength={200}
          value={note}
          onChange={(e) => setNote(e.currentTarget.value)}
        />
      </div>
      <p className="m-0 text-xs text-muted">{t("help")}</p>
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={!valid} loading={add.isPending}>
          {t("save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
