"use client";

import { Button, TextInput } from "@mantine/core";
import { IconPlus } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import {
  useAddAutomationSignIn,
  useAutomationSignIns,
  useRemoveAutomationSignIn,
  useVaultItems,
  type Automation,
  type VaultItem,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { useSure } from "@/lib/useSure";
import { DisabledReason, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Card, Empty, ListSkeleton, useNotify } from "../ui";
import { Select } from "../../Select";

/** The host of a saved address, or "" when it has none. */
export function hostOf(url: string | null | undefined): string {
  if (!url) return "";
  try {
    return new URL(url).hostname.toLowerCase();
  } catch {
    return "";
  }
}

/**
 * Saved logins this automation may use without asking, each on one site (ADR-0043). Only the
 * person gives them, here: the assistant cannot.
 */
export function SignIns({ automation: a }: { automation: Automation }) {
  const tips = useTranslations("tips");
  const t = useTranslations("automations.signIns");
  const notify = useNotify();
  const signIns = useAutomationSignIns(a.id);
  const logins = useVaultItems({ kind: "login" });
  const sure = useSure();
  const remove = useRemoveAutomationSignIn(a.id);
  const [adding, setAdding] = useState(false);
  const usable = (logins.data ?? []).filter((i) => !i.expired && hostOf(i.url) !== "");
  const noLogin = logins.data !== undefined && usable.length === 0;

  return (
    <Card
      id="automation-sign-ins"
      title={t("title")}
      intro={t("intro")}
      actions={
        <DisabledReason info={tips("signIn")} reason={noLogin ? t("noLogin") : null}>
          <Button
            size="xs"
            disabled={!usable.length}
            leftSection={<IconPlus size={14} aria-hidden="true" />}
            onClick={() => setAdding(true)}
          >
            {t("new")}
          </Button>
        </DisabledReason>
      }
    >
      {!signIns.data ? (
        <ListSkeleton />
      ) : signIns.data.length === 0 ? (
        <Empty>{t("empty")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-1 p-0" aria-label={t("title")}>
          {signIns.data.map((s) => (
            <li key={s.id} className="flex items-center justify-between gap-2 text-sm">
              <span>{t("item", { name: s.name, site: s.site })}</span>
              <Button
                size="compact-xs"
                variant="default"
                loading={remove.isPending}
                aria-label={t("removeNamed", { name: s.name, site: s.site })}
                onClick={() =>
                  void sure("signIn", { name: s.name, site: s.site }, () =>
                    remove.mutate(s.id, { onError: notify.error }),
                  )
                }
              >
                {t("remove")}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("new")}>
        <AddSignIn automation={a.id} logins={usable} onDone={() => setAdding(false)} />
      </FormModal>
    </Card>
  );
}

function AddSignIn({
  automation,
  logins,
  onDone,
}: {
  automation: string;
  logins: VaultItem[];
  onDone: () => void;
}) {
  const t = useTranslations("automations.signIns");
  const tc = useTranslations();
  const notify = useNotify();
  const add = useAddAutomationSignIn(automation);
  const [secretId, setSecretId] = useState<string | null>(null);
  const [site, setSite] = useState("");
  const errors = fieldErrors(add.error, tc);

  const pick = (id: string | null) => {
    setSecretId(id);
    setSite(hostOf(logins.find((i) => i.id === id)?.url));
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!secretId || !site.trim()) return;
    add.mutate(
      { secret_id: secretId, site: site.trim() },
      {
        onSuccess: () => {
          notify.saved();
          onDone();
        },
        // Field errors show under their field; anything else as a notification.
        onError: (err) => {
          if (Object.keys(fieldErrors(err, tc)).length === 0) notify.error(err);
        },
      },
    );
  };

  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("new")}>
      <Select
        label={t("login")}
        placeholder={t("loginPlaceholder")}
        data={logins.map((i) => ({ value: i.id, label: i.name }))}
        value={secretId}
        onChange={pick}
        error={errors.secret_id}
      />
      <TextInput
        label={t("site")}
        value={site}
        onChange={(e) => setSite(e.currentTarget.value)}
        error={errors.site}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton loading={add.isPending} disabled={!secretId || !site.trim()}>
          {t("add")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
