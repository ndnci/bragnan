"use client";

import type { Schemas } from "@bragnan/sdk";
import { Button, NumberInput, Progress, Radio, Switch, Textarea, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconCheck,
  IconCopy,
  IconEye,
  IconLock,
  IconPencil,
  IconPlus,
  IconTrash,
  IconUsers,
  IconX,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { ADMINISTRATION, CAPABILITIES, can, useRoleDescription, useRoleName } from "@/lib/access";
import { useBudgets, useDeleteRole, useMe, useRoles, useSaveRole } from "@/lib/api";
import { confirmAction } from "@/lib/confirm";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { formatMoney, MICROS, toMicros } from "@bragnan/client/money";
import { DisabledReason, Fact, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { Select } from "../Select";
import { Card, Empty, ListSkeleton, PanelSkeleton, useNotify } from "./ui";

type Role = Schemas["Role"];
type Limits = Schemas["RoleLimits"];

const PERIODS = ["day", "week", "month"] as const;
const USE = CAPABILITIES.filter((c) => !ADMINISTRATION.includes(c));

/** The limits of a role, one short line each. */
function useLimitLines(): (l: Limits, currency: string) => string[] {
  const t = useTranslations("roles.limitLine");
  const format = useFormatter();
  return (l, currency) => {
    const money = (micros: number) => formatMoney(format, micros, currency);
    const period = PERIODS.find((p) => p === l.limit_period) ?? "month";
    return [
      l.limit_micros != null && t(period, { amount: money(l.limit_micros) }),
      l.run_micros != null && t("request", { amount: money(l.run_micros) }),
      l.runs_at_once != null && t("atOnce", { count: l.runs_at_once }),
    ].filter((x): x is string => !!x);
  };
}

/** What the window is open on: a role, or a new one written from another. */
type Open = { role: Role | null; from: Role | null };

/**
 * Administration → Roles (ADR-0096): the roles that come with Bragnan, which stay as they are, and
 * those of the instance.
 */
export function RolesSettings() {
  const t = useTranslations("roles");
  const roles = useRoles();
  const name = useRoleName();
  const [open, setOpen] = useState<Open | null>(null);
  const all = roles.data?.roles ?? [];
  const list = (mine: boolean) => all.filter((r) => !r.key === mine);
  const row = (r: Role) => (
    <Row
      key={r.id}
      role={r}
      currency={roles.data!.currency}
      onOpen={() => setOpen({ role: r, from: null })}
      onDuplicate={() => setOpen({ role: null, from: r })}
    />
  );
  return (
    <Card
      id="roles-title"
      title={t("title")}
      intro={t("intro")}
      actions={
        <Button
          size="xs"
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          loading={!roles.data}
          onClick={() => setOpen({ role: null, from: null })}
        >
          {t("new")}
        </Button>
      }
    >
      {!roles.data ? (
        <ListSkeleton rows={6} />
      ) : (
        <>
          <section aria-labelledby="roles-provided" className="flex flex-col gap-2">
            <h4 id="roles-provided" className="m-0 text-[13px] font-semibold">
              {t("provided")}
            </h4>
            <ul className="m-0 flex list-none flex-col gap-2 p-0">{list(false).map(row)}</ul>
          </section>
          <section aria-labelledby="roles-own" className="flex flex-col gap-2">
            <h4 id="roles-own" className="m-0 text-[13px] font-semibold">
              {t("own")}
            </h4>
            {list(true).length === 0 ? (
              <Empty>{t("noneOwn")}</Empty>
            ) : (
              <ul className="m-0 flex list-none flex-col gap-2 p-0">{list(true).map(row)}</ul>
            )}
          </section>
        </>
      )}
      <FormModal
        opened={!!open}
        onClose={() => setOpen(null)}
        title={
          open?.role ? t(open.role.changeable ? "edit" : "view", { name: name(open.role) }) : open && t("new")
        }
        size="xl"
      >
        {open && roles.data && (
          <RoleForm
            key={open.role?.id ?? open.from?.id ?? "new"}
            {...open}
            currency={roles.data.currency}
            onDuplicate={() => setOpen({ role: null, from: open.role })}
            onDone={() => setOpen(null)}
          />
        )}
      </FormModal>
    </Card>
  );
}

function Row({
  role: r,
  currency,
  onOpen,
  onDuplicate,
}: {
  role: Role;
  currency: string;
  onOpen: () => void;
  onDuplicate: () => void;
}) {
  const t = useTranslations("roles");
  const tc = useTranslations();
  const name = useRoleName()(r);
  const description = useRoleDescription()(r);
  const lines = useLimitLines()(r, currency);
  const mine = useMe().data?.role.id === r.id;
  const remove = useDeleteRole();
  const notify = useNotify();
  const askDelete = async () => {
    if (!(await confirmAction({ message: t("deleteAsk", { name }), confirmLabel: tc("common.delete") })))
      return;
    remove.mutate(r.id, {
      onError: notify.error,
      onSuccess: () => notify.saved(t("deleted", { name })),
    });
  };
  return (
    <li
      className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2"
      data-testid={`role-${r.key ?? "own"}`}
    >
      <div className="min-w-0 flex-[1_1_260px]">
        <p className="m-0 flex flex-wrap items-center gap-2 text-sm font-medium">
          <span className="[overflow-wrap:anywhere]">{name}</span>
          {mine && (
            <InfoBadge info={t("yoursInfo")} size="xs" variant="light" color="accent">
              {t("yours")}
            </InfoBadge>
          )}
          {r.key && (
            <InfoBadge
              info={t("lockedInfo")}
              size="xs"
              variant="outline"
              color="gray"
              leftSection={<IconLock size={10} aria-hidden="true" />}
            >
              {t("locked")}
            </InfoBadge>
          )}
        </p>
        {description && <p className="m-0 mt-0.5 text-xs text-muted">{description}</p>}
        <p className="m-0 mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-muted">
          <Fact icon={IconUsers} info={t("people", { count: r.people })}>
            {r.people}
          </Fact>
          {[
            ...(r.autonomy ? [t(r.autonomy === "free" ? "autonomy.lineFree" : "autonomy.lineCareful")] : []),
            ...lines,
          ].join(" · ")}
        </p>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="compact-sm"
          variant="default"
          leftSection={
            r.changeable ? (
              <IconPencil size={14} aria-hidden="true" />
            ) : (
              <IconEye size={14} aria-hidden="true" />
            )
          }
          aria-label={`${t(r.changeable ? "change" : "open")}: ${name}`}
          onClick={onOpen}
        >
          {t(r.changeable ? "change" : "open")}
        </Button>
        <Button
          size="compact-sm"
          variant="default"
          leftSection={<IconCopy size={14} aria-hidden="true" />}
          aria-label={`${t("duplicate")}: ${name}`}
          onClick={onDuplicate}
        >
          {t("duplicate")}
        </Button>
        {r.changeable && (
          <DisabledReason reason={r.people > 0 ? t("inUse") : null}>
            <Button
              size="compact-sm"
              variant="default"
              color="red"
              leftSection={<IconTrash size={14} aria-hidden="true" />}
              aria-label={`${t("delete")}: ${name}`}
              disabled={r.people > 0}
              loading={remove.isPending}
              onClick={() => void askDelete()}
            >
              {t("delete")}
            </Button>
          </DisabledReason>
        )}
      </div>
    </li>
  );
}

const money = (micros: number | null | undefined): string | number => (micros == null ? "" : micros / MICROS);

function RoleForm({
  role,
  from,
  currency,
  onDuplicate,
  onDone,
}: Open & { currency: string; onDuplicate: () => void; onDone: () => void }) {
  const t = useTranslations("roles");
  const tc = useTranslations();
  const me = useMe().data?.role;
  const roleName = useRoleName();
  const roleDescription = useRoleDescription();
  const save = useSaveRole();
  const notify = useNotify();
  const start = role ?? from;
  const fixed = !!role && !role.changeable;
  const [name, setName] = useState(() =>
    role ? roleName(role) : from ? t("copyOf", { name: roleName(from) }) : "",
  );
  const [description, setDescription] = useState(() => (start ? roleDescription(start) : ""));
  const [chosen, setChosen] = useState<ReadonlySet<string>>(
    // A copy holds what its writer may give.
    () =>
      new Set(
        (start?.capabilities ?? ["ask", "write"]).filter(
          (c) => role || (c !== "owners" && can(me, c as never)),
        ),
      ),
  );
  const [period, setPeriod] = useState<string>(start?.limit_period ?? "month");
  const [amount, setAmount] = useState(() => money(start?.limit_micros));
  const [request, setRequest] = useState(() => money(start?.run_micros));
  // A copy is never freer than its writer may make it.
  const mayFree = can(me, "features") || !!me?.free;
  const [autonomy, setAutonomy] = useState<string>(() =>
    start?.autonomy === "free" && !role && !mayFree ? "" : (start?.autonomy ?? ""),
  );
  const [atOnce, setAtOnce] = useState<string | number>(start?.runs_at_once ?? "");
  const errs = fieldErrors(save.error, tc);

  const set = (ids: readonly string[], on: boolean) =>
    setChosen((was) => {
      const now = new Set(was);
      for (const id of ids)
        if (on) now.add(id);
        else now.delete(id);
      return now;
    });
  const submit = (e: FormEvent) => {
    e.preventDefault();
    save.mutate(
      {
        id: role?.id ?? null,
        body: {
          name: name.trim(),
          description: description.trim(),
          capabilities: CAPABILITIES.filter((c) => chosen.has(c)),
          limit_micros: amount === "" ? null : toMicros(amount),
          limit_period: period,
          run_micros: request === "" ? null : toMicros(request),
          runs_at_once: atOnce === "" ? null : Number(atOnce),
          autonomy: autonomy || null,
        },
      },
      {
        onSuccess: (r) => {
          notify.saved(t(role ? "saved" : "created", { name: r.name }));
          onDone();
        },
      },
    );
  };

  const group = (id: "administration" | "use", list: readonly (typeof CAPABILITIES)[number][]) => {
    const givable = list.filter((c) => c !== "owners" && can(me, c));
    return (
      <fieldset className="m-0 flex min-w-0 flex-col gap-3 rounded-xl border border-line p-3">
        <legend className="px-1 text-[13px] font-semibold">{t(`groups.${id}`)}</legend>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="m-0 min-w-0 flex-[1_1_220px] text-xs text-muted">{t(`groupsHelp.${id}`)}</p>
          {!fixed && (
            <div className="flex gap-2">
              <Button size="compact-xs" variant="subtle" onClick={() => set(givable, true)}>
                {t("allOn")}
              </Button>
              <Button size="compact-xs" variant="subtle" onClick={() => set(list, false)}>
                {t("allOff")}
              </Button>
            </div>
          )}
        </div>
        <div className="grid gap-x-5 gap-y-3 sm:grid-cols-2">
          {list.map((c) => {
            const reason = c === "owners" ? t("ownersOnly") : !fixed && !can(me, c) ? t("notYours") : null;
            if (c === "owners" && !fixed) return null;
            return (
              <DisabledReason key={c} reason={fixed ? null : reason} className="block">
                <Switch
                  label={t(`capabilities.${c}.name`)}
                  description={t(`capabilities.${c}.help`)}
                  checked={chosen.has(c)}
                  disabled={fixed || !!reason}
                  data-reason-shown={fixed || undefined}
                  onChange={(e) => set([c], e.currentTarget.checked)}
                />
              </DisabledReason>
            );
          })}
        </div>
      </fieldset>
    );
  };

  return (
    <form onSubmit={submit} className="flex flex-col gap-4" aria-label={role ? roleName(role) : t("new")}>
      {fixed && (
        <Alert color="gray" variant="light" icon={<IconLock size={18} aria-hidden="true" />}>
          {role.key ? t("lockedInfo") : role.id === me?.id ? t("yoursInfo") : t("aboveYours")}
        </Alert>
      )}
      {!fixed && (
        <div className="grid gap-3">
          <TextInput
            label={t("name")}
            placeholder={t("namePlaceholder")}
            maxLength={60}
            required
            data-autofocus
            value={name}
            onChange={(e) => setName(e.currentTarget.value)}
            error={errs.name}
          />
          <Textarea
            label={t("description")}
            description={t("descriptionHelp")}
            maxLength={300}
            autosize
            minRows={2}
            value={description}
            onChange={(e) => setDescription(e.currentTarget.value)}
            error={errs.description}
          />
        </div>
      )}
      {group("use", USE)}
      {group("administration", ADMINISTRATION)}
      <fieldset className="m-0 flex min-w-0 flex-col gap-3 rounded-xl border border-line p-3">
        <legend className="px-1 text-[13px] font-semibold">{t("autonomy.title")}</legend>
        <Radio.Group value={autonomy} onChange={setAutonomy} description={t("autonomy.help")}>
          <div className="mt-2 flex flex-col gap-3">
            {(["", "careful", "free"] as const).map((v) => {
              const id = v || "follow";
              const reason = v === "free" && !fixed && !mayFree ? t("autonomy.notYours") : null;
              return (
                <DisabledReason key={id} reason={reason} className="block">
                  <Radio
                    value={v}
                    label={t(`autonomy.${id}`)}
                    description={t(`autonomy.${id}Help`)}
                    disabled={fixed || !!reason}
                    data-reason-shown={fixed || undefined}
                  />
                </DisabledReason>
              );
            })}
          </div>
        </Radio.Group>
      </fieldset>
      <fieldset className="m-0 flex min-w-0 flex-col gap-3 rounded-xl border border-line p-3">
        <legend className="px-1 text-[13px] font-semibold">{t("limits")}</legend>
        <p className="m-0 text-xs text-muted">{t("limitsHelp")}</p>
        <div className="grid items-start gap-3 sm:grid-cols-2">
          <NumberInput
            label={t("amount", { currency })}
            min={0}
            decimalScale={2}
            readOnly={fixed}
            placeholder={t("noLimits")}
            value={amount}
            onChange={setAmount}
            error={errs.limit_micros}
          />
          <Select
            label={t("period")}
            value={period}
            allowDeselect={false}
            disabled={fixed}
            data-reason-shown={fixed || undefined}
            data={PERIODS.map((p) => ({ value: p, label: t(`periods.${p}`) }))}
            onChange={(v) => v && setPeriod(v)}
            error={errs.limit_period}
          />
          <NumberInput
            label={t("perRequest", { currency })}
            description={t("perRequestHelp")}
            min={0}
            decimalScale={2}
            readOnly={fixed}
            placeholder={t("noLimits")}
            value={request}
            onChange={setRequest}
            error={errs.run_micros}
          />
          <NumberInput
            label={t("atOnce")}
            description={t("atOnceHelp")}
            min={1}
            max={50}
            allowDecimal={false}
            readOnly={fixed}
            placeholder={t("noLimits")}
            value={atOnce}
            onChange={setAtOnce}
            error={errs.runs_at_once}
          />
        </div>
      </fieldset>
      {save.error && (
        <Alert color="red" variant="light">
          {errs.capabilities ?? errs.role ?? errorMessage(save.error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onDone}>
        {fixed ? (
          <Button leftSection={<IconCopy size={16} aria-hidden="true" />} onClick={onDuplicate}>
            {t("duplicate")}
          </Button>
        ) : (
          <SubmitButton disabled={!name.trim()} loading={save.isPending}>
            {t(role ? "save" : "create")}
          </SubmitButton>
        )}
      </FormActions>
    </form>
  );
}

/** My Bragnan → General: the role of the person, what it allows and how much of its limit is used. */
export function MyRole() {
  const t = useTranslations("roles");
  const role = useMe().data?.role;
  const currency = useBudgets().data?.currency;
  const format = useFormatter();
  const name = useRoleName();
  const description = useRoleDescription();
  const limits = useLimitLines();
  if (!role || !currency) return <PanelSkeleton rows={1} />;
  const allowed = CAPABILITIES.filter((c) => can(role, c));
  // What runs the instance is only worth a line for those who have some of it.
  const refused = USE.filter((c) => !can(role, c));
  const lines = limits(role, currency);
  const used =
    role.limit_micros && role.spent_micros != null ? (role.spent_micros / role.limit_micros) * 100 : null;
  return (
    <section
      className="flex flex-col gap-3 rounded-2xl border border-line bg-bg p-4 md:col-span-2"
      aria-labelledby="my-role"
      data-testid="my-role"
    >
      <div>
        <h3 id="my-role" className="m-0 text-[15px] font-semibold">
          {t("mine.title")}: {name(role)}
        </h3>
        <p className="m-0 mt-1 text-xs text-muted">{description(role) || t("mine.intro")}</p>
        {description(role) && <p className="m-0 mt-1 text-xs text-muted">{t("mine.intro")}</p>}
      </div>
      <dl className="m-0 grid gap-2 text-xs">
        <List icon="yes" title={t("mine.may")}>
          {allowed.length ? allowed.map((c) => t(`capabilities.${c}.name`)).join(" · ") : t("mine.nothing")}
        </List>
        {refused.length > 0 && (
          <List icon="no" title={t("mine.mayNot")}>
            {refused.map((c) => t(`capabilities.${c}.name`)).join(" · ")}
          </List>
        )}
        {/* A recording of the demo made before this setting says nothing of it. */}
        {role.free !== undefined && (
          <List title={t("autonomy.title")}>
            {t(role.free ? "autonomy.freeHelp" : "autonomy.carefulHelp")}
          </List>
        )}
        {lines.length > 0 && <List title={t("limits")}>{lines.join(" · ")}</List>}
      </dl>
      {used !== null && (
        <div className="flex flex-col gap-1">
          <Progress
            value={Math.min(used, 100)}
            color={used >= 100 ? "red" : used >= 80 ? "yellow" : "accent"}
            size="sm"
            aria-labelledby="my-role-spent"
          />
          <p id="my-role-spent" className="m-0 text-xs text-muted">
            {t("mine.spent", {
              spent: formatMoney(format, role.spent_micros!, currency),
              limit: formatMoney(format, role.limit_micros!, currency),
            })}
          </p>
        </div>
      )}
    </section>
  );
}

function List({ icon, title, children }: { icon?: "yes" | "no"; title: string; children: React.ReactNode }) {
  const Icon = icon === "yes" ? IconCheck : IconX;
  return (
    <div>
      <dt className="flex items-center gap-1 font-semibold">
        {icon && (
          <Icon size={13} className={icon === "yes" ? "text-accent" : "text-muted"} aria-hidden="true" />
        )}
        {title}
      </dt>
      <dd className="m-0 text-muted">{children}</dd>
    </div>
  );
}
