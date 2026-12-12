"use client";

import { Button, Select, TextInput } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  useAddAutomationSignIn,
  useAutomationSignIns,
  useRemoveAutomationSignIn,
  useVaultItems,
  type Automation,
} from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import { Card, Empty, ListSkeleton, useNotify } from "../ui";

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
  const t = useTranslations("automations.signIns");
  const tc = useTranslations();
  const notify = useNotify();
  const signIns = useAutomationSignIns(a.id);
  const logins = useVaultItems({ kind: "login" });
  const add = useAddAutomationSignIn(a.id);
  const remove = useRemoveAutomationSignIn(a.id);
  const [secretId, setSecretId] = useState<string | null>(null);
  const [site, setSite] = useState("");
  const errors = fieldErrors(add.error, tc);
  const usable = (logins.data ?? []).filter((i) => !i.expired && hostOf(i.url) !== "");

  const pick = (id: string | null) => {
    setSecretId(id);
    setSite(hostOf(usable.find((i) => i.id === id)?.url));
  };
  const submit = () => {
    if (!secretId || !site.trim()) return;
    add.mutate(
      { secret_id: secretId, site: site.trim() },
      {
        onSuccess: () => {
          setSecretId(null);
          setSite("");
        },
        // Field errors show under their field; anything else as a notification.
        onError: (e) => {
          if (Object.keys(fieldErrors(e, tc)).length === 0) notify.error(e);
        },
      },
    );
  };

  return (
    <Card id="automation-sign-ins" title={t("title")} intro={t("intro")}>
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
                onClick={() => remove.mutate(s.id, { onError: notify.error })}
              >
                {t("remove")}
              </Button>
            </li>
          ))}
        </ul>
      )}
      {logins.data && usable.length === 0 ? (
        <p className="m-0 mt-2 text-xs text-muted">{t("noLogin")}</p>
      ) : (
        <form
          className="mt-3 flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            submit();
          }}
        >
          <Select
            label={t("login")}
            placeholder={t("loginPlaceholder")}
            data={usable.map((i) => ({ value: i.id, label: i.name }))}
            value={secretId}
            onChange={pick}
            error={errors.secret_id}
            searchable
            className="min-w-48 flex-1"
          />
          <TextInput
            label={t("site")}
            value={site}
            onChange={(e) => setSite(e.currentTarget.value)}
            error={errors.site}
            className="min-w-40 flex-1"
          />
          <Button type="submit" loading={add.isPending} disabled={!secretId || !site.trim()}>
            {t("add")}
          </Button>
        </form>
      )}
    </Card>
  );
}
