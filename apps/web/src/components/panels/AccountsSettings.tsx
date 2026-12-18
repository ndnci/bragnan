"use client";

import type { Schemas } from "@bragnan/sdk";
import { Alert, Button } from "@mantine/core";
import { IconUserCheck, IconUserOff } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useAccounts, useMe, useSetAccountActive } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useRelativeTime } from "@/lib/time";
import { DisabledReason, InfoBadge } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { Card, ListSkeleton, useNotify } from "./ui";

type Account = Schemas["Account"];

/**
 * Administration → Members: the accounts of the instance and whether they can sign in. An
 * administrator deactivates someone who left (sign-in refused, signed out everywhere, data kept)
 * and reactivates them; they never see what a person keeps.
 */
export function AccountsSettings() {
  const t = useTranslations("accounts");
  const accounts = useAccounts();
  const { data: me } = useMe();
  const [changing, setChanging] = useState<Account | null>(null);
  return (
    <Card id="accounts-title" title={t("title")} intro={t("intro")}>
      {!accounts.data || !me ? (
        <ListSkeleton />
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("title")}>
          {accounts.data.map((a) => (
            <Row key={a.id} account={a} self={a.id === me.user.id} onChange={() => setChanging(a)} />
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
    </Card>
  );
}

function Row({ account: a, self, onChange }: { account: Account; self: boolean; onChange: () => void }) {
  const t = useTranslations("accounts");
  const relative = useRelativeTime();
  const disabled = !!a.disabled_at;
  return (
    <li className="flex flex-wrap items-center gap-3 rounded-xl border border-line bg-surface px-3 py-2">
      <div className="min-w-0 flex-1">
        <p className="m-0 truncate text-sm font-medium">
          {a.display_name}
          {self && <span className="text-muted"> · {t("you")}</span>}
        </p>
        <p className="m-0 truncate text-xs text-muted">{a.email}</p>
        <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-muted">
          {a.is_instance_admin && (
            <InfoBadge info={t("adminInfo")} size="xs" variant="light" color="accent">
              {t("admin")}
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
      <DisabledReason reason={self ? t("notYourself") : null}>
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
          disabled={self}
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
