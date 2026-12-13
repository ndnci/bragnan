"use client";

import { Button, PasswordInput } from "@mantine/core";
import { IconLink } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { useLinkIdentity, useLinkedIdentities, useOidcStatus, useUnlinkIdentity } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useNoPasswordNote } from "./PasswordSettings";
import { useNotify, ListSkeleton } from "./ui";

/** Accounts at the instance's sign-in provider linked to this person (B-009). */
export function SingleSignOn() {
  const t = useTranslations("sso");
  const format = useFormatter();
  const status = useOidcStatus();
  const enabled = Boolean(status.data?.enabled);
  const identities = useLinkedIdentities(enabled);
  const unlink = useUnlinkIdentity();
  const notify = useNotify();
  const tc = useTranslations();
  const [linking, setLinking] = useState(false);
  if (!enabled) return null;
  const name = status.data?.name ?? "";
  const date = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "medium" });

  return (
    <section
      className="flex flex-col gap-4 rounded-2xl border border-line bg-bg p-4"
      aria-labelledby="single-sign-on"
    >
      <h3 id="single-sign-on" className="m-0 text-[15px] font-semibold">
        {t("title", { name })}
      </h3>
      <p className="m-0 text-sm text-muted">{t("intro", { name })}</p>
      {identities.isLoading ? (
        <ListSkeleton />
      ) : identities.data?.length ? (
        <ul className="m-0 flex list-none flex-col gap-1 p-0" aria-label={t("linkedList")}>
          {identities.data.map((i) => (
            <li key={i.id} className="flex flex-wrap items-center justify-between gap-2 py-1">
              <span className="min-w-0 text-sm">
                <span className="break-all font-medium">{i.email ?? t("noEmail")}</span>{" "}
                <span className="text-muted">
                  {t("linkedOn", { date: date(i.created_at) })}
                  {i.last_used_at && ` · ${t("lastUsed", { date: date(i.last_used_at) })}`}
                </span>
              </span>
              <Button
                size="compact-xs"
                variant="subtle"
                color="red"
                loading={unlink.isPending && unlink.variables === i.id}
                onClick={() =>
                  unlink.mutate(i.id, {
                    onSuccess: () => notify.saved(t("unlinked")),
                    onError: (e) => notify.warn(errorMessage(e, tc)),
                  })
                }
              >
                {t("unlink")}
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      {linking ? (
        <LinkForm name={name} onCancel={() => setLinking(false)} />
      ) : (
        !identities.data?.length && (
          <Button
            size="xs"
            variant="light"
            className="self-start"
            leftSection={<IconLink size={14} aria-hidden="true" />}
            onClick={() => setLinking(true)}
          >
            {t("link", { name })}
          </Button>
        )
      )}
    </section>
  );
}

function LinkForm({ name, onCancel }: { name: string; onCancel: () => void }) {
  const noPassword = useNoPasswordNote();
  const t = useTranslations("sso");
  const tc = useTranslations();
  const link = useLinkIdentity();
  const [password, setPassword] = useState("");
  const errs = fieldErrors(link.error, tc);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    // The provider's page, then back to Your account → Security.
    link.mutate(password, { onSuccess: (r) => window.location.assign(r.url) });
  };
  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("link", { name })}>
      <PasswordInput
        size="xs"
        label={t("password")}
        description={noPassword ?? t("passwordHelp", { name })}
        autoComplete="current-password"
        required
        value={password}
        onChange={(e) => setPassword(e.currentTarget.value)}
        error={errs.password ?? (link.error && !errs.password ? errorMessage(link.error, tc) : undefined)}
      />
      <div className="flex gap-2">
        <Button size="xs" type="submit" loading={link.isPending || link.isSuccess} disabled={!password}>
          {t("proceed", { name })}
        </Button>
        <Button size="xs" variant="default" onClick={onCancel}>
          {tc("common.cancel")}
        </Button>
      </div>
    </form>
  );
}
