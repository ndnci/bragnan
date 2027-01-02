"use client";

import type { Schemas } from "@bragnan/sdk";
import { Button } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconUserCheck, IconUserOff, IconUserShield } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { ADMINISTRATION, can, useRoleDescription, useRoleName } from "@/lib/access";
import { useAccounts, useMe, useRoles, useSetAccountActive, useSetAccountRole } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useRelativeTime } from "@/lib/time";
import { DisabledReason, InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { RoleSelect } from "../RoleSelect";
import { OptionCard } from "./OptionsSettings";
import { Card, ListSkeleton, useNotify } from "./ui";

type Account = Schemas["Account"];
type Role = Schemas["Role"];

/**
 * Administration → Members: the accounts of the instance, their roles and whether they can sign in.
 * Someone who manages people gives a role, deactivates the account of someone who left (sign-in
 * refused, signed out everywhere, data kept) and reactivates it; they never see what a person keeps.
 */
export function AccountsSettings() {
  const { data: me } = useMe();
  return (
    <div className="flex flex-col gap-4">
      <Accounts />
      {can(me?.role, "features") && <OptionCard id="found" />}
    </div>
  );
}

function Accounts() {
  const t = useTranslations("accounts");
  const accounts = useAccounts();
  const { data: me } = useMe();
  const roles = useRoles();
  const [changing, setChanging] = useState<Account | null>(null);
  const [giving, setGiving] = useState<Account | null>(null);
  return (
    <Card id="accounts-title" title={t("title")} intro={t("intro")}>
      {!accounts.data || !roles.data || !me ? (
        <ListSkeleton />
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {accounts.data.map((a) => (
            <Row
              key={a.id}
              account={a}
              role={roles.data.roles.find((r) => r.id === a.role_id)}
              self={a.id === me.user.id}
              onChange={() => setChanging(a)}
              onRole={() => setGiving(a)}
            />
          ))}
        </ul>
      )}
      <FormModal
        opened={!!changing}
        onClose={() => setChanging(null)}
        title={changing?.disabled_at ? t("reactivateTitle") : t("deactivateTitle")}
        size="md"
      >
        {changing && <Confirm account={changing} onDone={() => setChanging(null)} />}
      </FormModal>
      <FormModal
        opened={!!giving}
        onClose={() => setGiving(null)}
        title={giving && t("changeRoleOf", { name: giving.display_name })}
        size="md"
      >
        {giving && roles.data && (
          <GiveRole account={giving} roles={roles.data.roles} onDone={() => setGiving(null)} />
        )}
      </FormModal>
    </Card>
  );
}

function Row({
  account: a,
  role,
  self,
  onChange,
  onRole,
}: {
  account: Account;
  role: Role | undefined;
  self: boolean;
  onChange: () => void;
  onRole: () => void;
}) {
  const t = useTranslations("accounts");
  const relative = useRelativeTime();
  const name = useRoleName();
  const description = useRoleDescription();
  const disabled = !!a.disabled_at;
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="words">
        <p className="m-0 truncate text-sm font-medium">
          {a.display_name}
          {self && <span className="text-muted"> · {t("you")}</span>}
        </p>
        <p className="m-0 truncate text-xs text-muted">{a.email}</p>
        <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-muted">
          {role && (
            <InfoBadge
              info={description(role) || name(role)}
              size="xs"
              variant="light"
              color={role.capabilities.some((c) => ADMINISTRATION.some((x) => x === c)) ? "accent" : "gray"}
              tt="none"
            >
              {name(role)}
            </InfoBadge>
          )}
          {disabled ? (
            <InfoBadge info={t("deactivatedInfo")} size="xs" variant="light" color="red">
              {t("deactivated")}
            </InfoBadge>
          ) : (
            <InfoBadge info={t("activeInfo")} size="xs" variant="light" color="gray">
              {t("active")}
            </InfoBadge>
          )}
          <span>{a.last_seen_at ? t("lastSeen", { when: relative(a.last_seen_at) }) : t("neverSeen")}</span>
        </div>
      </div>
      <DisabledReason reason={self ? t("notYourRole") : a.changeable ? null : t("aboveYou")}>
        <Button
          size="compact-sm"
          variant="default"
          leftSection={<IconUserShield size={14} aria-hidden="true" />}
          disabled={!a.changeable}
          aria-label={`${t("changeRole")}: ${a.display_name}`}
          onClick={onRole}
        >
          {t("changeRole")}
        </Button>
      </DisabledReason>
      <DisabledReason reason={self ? t("notYourself") : a.changeable ? null : t("aboveYou")}>
        <Button
          size="compact-sm"
          variant={disabled ? "light" : "default"}
          color={disabled ? "accent" : "red"}
          leftSection={
            disabled ? (
              <IconUserCheck size={14} aria-hidden="true" />
            ) : (
              <IconUserOff size={14} aria-hidden="true" />
            )
          }
          disabled={!a.changeable}
          onClick={onChange}
        >
          {disabled ? t("reactivate") : t("deactivate")}
        </Button>
      </DisabledReason>
    </li>
  );
}

function Confirm({ account: a, onDone }: { account: Account; onDone: () => void }) {
  const t = useTranslations("accounts");
  const tc = useTranslations();
  const set = useSetAccountActive();
  const notify = useNotify();
  const [error, setError] = useState<string | null>(null);
  const reactivating = !!a.disabled_at;
  return (
    <div className="flex flex-col gap-4">
      <p className="m-0 text-sm">
        {reactivating
          ? t("reactivateConfirm", { name: a.display_name })
          : t("deactivateConfirm", { name: a.display_name })}
      </p>
      {error && (
        <Alert color="red" variant="light">
          {error}
        </Alert>
      )}
      <FormActions onCancel={onDone}>
        <Button
          color={reactivating ? "accent" : "red"}
          loading={set.isPending}
          onClick={() =>
            set.mutate(
              { id: a.id, active: reactivating },
              {
                onError: (e) => setError(fieldErrors(e, tc).user_id ?? errorMessage(e, tc)),
                onSuccess: () => {
                  notify.saved(
                    reactivating
                      ? t("reactivated", { name: a.display_name })
                      : t("deactivatedDone", { name: a.display_name }),
                  );
                  onDone();
                },
              },
            )
          }
        >
          {reactivating ? t("reactivate") : t("deactivate")}
        </Button>
      </FormActions>
    </div>
  );
}

function GiveRole({ account: a, roles, onDone }: { account: Account; roles: Role[]; onDone: () => void }) {
  const t = useTranslations("accounts");
  const tc = useTranslations();
  const name = useRoleName();
  const give = useSetAccountRole();
  const notify = useNotify();
  const [chosen, setChosen] = useState(a.role_id);
  const role = roles.find((r) => r.id === chosen);
  const errs = fieldErrors(give.error, tc);
  return (
    <form
      className="flex flex-col gap-4"
      aria-label={t("changeRoleOf", { name: a.display_name })}
      onSubmit={(e) => {
        e.preventDefault();
        give.mutate(
          { id: a.id, role_id: chosen },
          {
            onSuccess: () => {
              notify.saved(t("roleGiven", { name: a.display_name, role: role ? name(role) : "" }));
              onDone();
            },
          },
        );
      }}
    >
      <RoleSelect
        label={t("role")}
        description={t("changeRoleHelp")}
        roles={roles}
        value={chosen}
        onChange={setChosen}
        error={errs.role_id}
      />
      {give.error && !errs.role_id && (
        <Alert color="red" variant="light">
          {errs.user_id ?? errorMessage(give.error, tc)}
        </Alert>
      )}
      <FormActions onCancel={onDone}>
        <SubmitButton disabled={chosen === a.role_id} reason={t("sameRole")} loading={give.isPending}>
          {t("giveRole")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
