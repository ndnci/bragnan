"use client";

import type { Schemas } from "@bragnan/sdk";
import { Button, PasswordInput, TextInput } from "@mantine/core";
import { IconLink } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import {
  useLinkDirectory,
  useLinkedIdentities,
  useLinkIdentity,
  useOidcStatus,
  useUnlinkIdentity,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useSure } from "@/lib/useSure";
import { SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { useNoPasswordNote } from "./PasswordSettings";
import { Card, ListSkeleton, useNotify } from "./ui";

type Way = Schemas["LinkedIdentity"]["way"];

/** The accounts of this person elsewhere that open this one: a card for each way the instance has (B-009). */
export function SingleSignOn() {
  const status = useOidcStatus().data;
  const ways: { way: Way; name: string }[] = [
    ...(status?.enabled ? [{ way: "oidc" as const, name: status.name ?? "" }] : []),
    ...(status?.saml ? [{ way: "saml" as const, name: status.saml }] : []),
    ...(status?.directory ? [{ way: "ldap" as const, name: status.directory }] : []),
  ];
  return ways.map((w) => <Linked key={w.way} {...w} />);
}

function Linked({ way, name }: { way: Way; name: string }) {
  const t = useTranslations("sso");
  const format = useFormatter();
  const identities = useLinkedIdentities(true);
  const sure = useSure();
  const unlink = useUnlinkIdentity();
  const notify = useNotify();
  const tc = useTranslations();
  const [linking, setLinking] = useState(false);
  const date = (iso: string) => format.dateTime(new Date(iso), { dateStyle: "medium" });
  // A server older than the app only knows one way.
  const linked = identities.data?.filter((i) => (i.way ?? "oidc") === way) ?? [];
  const close = () => setLinking(false);

  return (
    <Card
      id={way === "oidc" ? "single-sign-on" : `single-sign-on-${way}`}
      title={t("title", { name })}
      intro={t(way === "ldap" ? "directoryIntro" : "intro", { name })}
      actions={
        !identities.isLoading &&
        !linked.length && (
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
      ) : linked.length ? (
        <ul className="m-0 flex list-none flex-col gap-1 p-0" aria-label={t("linkedList")}>
          {linked.map((i) => (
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
      <FormModal opened={linking} onClose={close} title={t("link", { name })}>
        {way === "ldap" ? (
          <DirectoryForm name={name} onDone={close} />
        ) : (
          <LinkForm way={way} name={name} onCancel={close} />
        )}
      </FormModal>
    </Card>
  );
}

function LinkForm({ way, name, onCancel }: { way: "oidc" | "saml"; name: string; onCancel: () => void }) {
  const noPassword = useNoPasswordNote();
  const t = useTranslations("sso");
  const tc = useTranslations();
  const link = useLinkIdentity();
  const [password, setPassword] = useState("");
  const errs = fieldErrors(link.error, tc);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    // The provider's page, then back to My Bragnan → Security.
    link.mutate({ way, password }, { onSuccess: (r) => window.location.assign(r.url) });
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

/** A directory has no page of its own: the name and the password there are typed here. */
function DirectoryForm({ name, onDone }: { name: string; onDone: () => void }) {
  const noPassword = useNoPasswordNote();
  const t = useTranslations("sso");
  const tc = useTranslations();
  const link = useLinkDirectory();
  const notify = useNotify();
  const [password, setPassword] = useState("");
  const [login, setLogin] = useState("");
  const [theirs, setTheirs] = useState("");
  const errs = fieldErrors(link.error, tc);
  const other =
    link.error && !errs.password && !errs.directory_password ? errorMessage(link.error, tc) : undefined;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    link.mutate(
      { password, login, directory_password: theirs },
      {
        onSuccess: () => {
          notify.saved(t("linked"));
          onDone();
        },
      },
    );
  };
  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("link", { name })}>
      <PasswordInput
        data-autofocus
        label={t("password")}
        description={noPassword}
        autoComplete="current-password"
        required
        value={password}
        onChange={(e) => setPassword(e.currentTarget.value)}
        error={errs.password}
      />
      <TextInput
        label={t("directoryLogin", { name })}
        autoCapitalize="none"
        autoComplete="off"
        spellCheck={false}
        required
        value={login}
        onChange={(e) => setLogin(e.currentTarget.value)}
      />
      <PasswordInput
        label={t("directoryPassword", { name })}
        autoComplete="off"
        required
        value={theirs}
        onChange={(e) => setTheirs(e.currentTarget.value)}
        error={errs.directory_password ? t("directoryRefused", { name }) : other}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton loading={link.isPending} disabled={!password || !login.trim() || !theirs}>
          {t("link", { name })}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
