"use client";

import { Button, PasswordInput } from "@mantine/core";
import { IconLink } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { useLinkIdentity, useLinkedIdentities, useOidcStatus, useUnlinkIdentity } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useSure } from "@/lib/useSure";
import { SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { useNoPasswordNote } from "./PasswordSettings";
import { Card, ListSkeleton, useNotify } from "./ui";

/** Accounts at the instance's sign-in provider linked to this person (B-009). */
export function SingleSignOn() {
  const t = useTranslations("sso");
  const format = useFormatter();
  const status = useOidcStatus();
  const enabled = Boolean(status.data?.enabled);
  const identities = useLinkedIdentities(enabled);
  const sure = useSure();
  const unlink = useUnlinkIdentity();
  const notify = useNotify();
  const tc = useTranslations();
  const [linking, setLinking] = useState(false);
  if (!enabled) return null;
  const name = status.data?.name ?? "";
  const date = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "medium" });

  return (
    <Card
      id="single-sign-on"
      title={t("title", { name })}
      intro={t("intro", { name })}
      actions={
        !identities.isLoading &&
        !identities.data?.length && (
          <Button
            size="xs"
            leftSection={<IconLink size={14} aria-hidden="true" />}
            onClick={() => setLinking(true)}
          >
            {t("link", { name })}
          </Button>
        )
      }
    >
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
                  void sure("signOn", {}, () =>
                    unlink.mutate(i.id, {
                      onSuccess: () => notify.saved(t("unlinked")),
                      onError: (e) => notify.warn(errorMessage(e, tc)),
                    }),
                  )
                }
              >
                {t("unlink")}
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      <FormModal opened={linking} onClose={() => setLinking(false)} title={t("link", { name })}>
        <LinkForm name={name} onCancel={() => setLinking(false)} />
      </FormModal>
    </Card>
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
    // The provider's page, then back to My Bragnan → Security.
    link.mutate(password, { onSuccess: (r) => window.location.assign(r.url) });
  };
  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("link", { name })}>
      <PasswordInput
        data-autofocus
        label={t("password")}
        description={noPassword ?? t("passwordHelp", { name })}
        autoComplete="current-password"
        required
        value={password}
        onChange={(e) => setPassword(e.currentTarget.value)}
        error={errs.password ?? (link.error && !errs.password ? errorMessage(link.error, tc) : undefined)}
      />
      <FormActions onCancel={onCancel}>
        <SubmitButton loading={link.isPending || link.isSuccess} disabled={!password}>
          {t("proceed", { name })}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
