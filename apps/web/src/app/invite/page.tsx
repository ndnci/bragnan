"use client";

import { Alert, Button, Loader, PasswordInput, Select, TextInput } from "@mantine/core";
import { ApiError, unwrap } from "@bragnan/sdk";
import { localeNames, locales } from "@bragnan/i18n";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useEffect, useState, useSyncExternalStore, type FormEvent } from "react";
import { AuthShell } from "@/components/AuthShell";
import { api, keys, useAcceptMyInvitation, useMe } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { setLocaleCookie } from "@/lib/locale";

let capturedToken: string | undefined;
/** Reads the invitation token from the URL fragment once (the fragment is never sent to servers). */
function fragmentToken(): string {
  if (capturedToken === undefined) {
    const match = window.location.hash.match(/token=([^&]+)/);
    capturedToken = match?.[1] ? decodeURIComponent(match[1]) : "";
  }
  return capturedToken;
}
const noopSubscribe = () => () => {};

/** Opening an invitation link (B-012): create an account, or accept from the account you have. */
export default function InvitePage() {
  const t = useTranslations();
  const token = useSyncExternalStore(noopSubscribe, fragmentToken, () => "");
  const preview = useQuery({
    queryKey: ["invitation-preview", token],
    enabled: Boolean(token),
    retry: false,
    queryFn: () => unwrap(api.POST("/api/v1/invitations/preview", { body: { token } })),
  });

  // Keep the token out of the address bar (and so out of history and screenshots) once read.
  useEffect(() => {
    if (token && window.location.hash) history.replaceState(null, "", window.location.pathname);
  }, [token]);

  if (!token || preview.isError) {
    const limited = preview.error instanceof ApiError && preview.error.status === 429;
    return (
      <AuthShell
        title={t("invite.title")}
        subtitle={limited ? errorMessage(preview.error, t) : t("invite.invalid")}
      >
        <Button fullWidth component="a" href="/login">
          {t("setup.goToLogin")}
        </Button>
      </AuthShell>
    );
  }
  const p = preview.data;
  if (!p) {
    return (
      <AuthShell title={t("invite.title")} subtitle="">
        <Loader size="sm" />
      </AuthShell>
    );
  }
  const subtitle = p.workspace_name
    ? t("invite.toSpace", {
        name: p.invited_by_name,
        place: p.workspace_name,
        role: t(`people.roles.${p.role}`),
      })
    : t("invite.toInstance", { name: p.invited_by_name });
  return (
    <AuthShell title={t("invite.title")} subtitle={subtitle}>
      {p.account_exists ? (
        <Existing token={token} email={p.email} />
      ) : (
        <NewAccount token={token} email={p.email} />
      )}
    </AuthShell>
  );
}

function Existing({ token, email }: { token: string; email: string }) {
  const t = useTranslations();
  const router = useRouter();
  const me = useMe();
  const accept = useAcceptMyInvitation();
  if (me.isLoading) return <Loader size="sm" />;
  const signedInAs = me.data?.user.email;
  if (signedInAs && signedInAs.toLowerCase() === email.toLowerCase()) {
    return (
      <div className="flex flex-col gap-3">
        {accept.error && (
          <Alert color="red" variant="light">
            {errorMessage(accept.error, t)}
          </Alert>
        )}
        <Button
          fullWidth
          loading={accept.isPending}
          onClick={() => accept.mutate({ token }, { onSuccess: () => router.replace("/") })}
        >
          {t("people.accept")}
        </Button>
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-sm text-ink">
        {signedInAs ? t("invite.otherAccount", { email }) : t("invite.signIn", { email })}
      </p>
      {!signedInAs && (
        <Button fullWidth component="a" href="/login">
          {t("setup.goToLogin")}
        </Button>
      )}
    </div>
  );
}

function NewAccount({ token, email }: { token: string; email: string }) {
  const t = useTranslations();
  const router = useRouter();
  const qc = useQueryClient();
  const currentLocale = useLocale();
  const [displayName, setDisplayName] = useState("");
  const [password, setPassword] = useState("");
  const [agentName, setAgentName] = useState("Bragnan");
  const [locale, setLocale] = useState(currentLocale);
  const [error, setError] = useState<unknown>(null);
  const [pending, setPending] = useState(false);
  const errs = fieldErrors(error, t);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setPending(true);
    setError(null);
    try {
      await unwrap(
        api.POST("/api/v1/invitations/accept", {
          body: {
            token,
            display_name: displayName,
            password,
            agent_name: agentName,
            locale,
            timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC",
          },
        }),
      );
      setLocaleCookie(locale);
      await qc.invalidateQueries({ queryKey: keys.me });
      router.replace("/");
      router.refresh();
    } catch (err) {
      setError(err);
    } finally {
      setPending(false);
    }
  };

  const topError = error && !Object.keys(errs).length ? errorMessage(error, t) : null;
  return (
    <form onSubmit={submit} className="flex flex-col gap-3" noValidate>
      {topError && (
        <Alert color="red" variant="light">
          {topError}
        </Alert>
      )}
      <TextInput label={t("setup.email")} value={email} readOnly autoComplete="email" />
      <TextInput
        label={t("setup.displayName")}
        value={displayName}
        onChange={(e) => setDisplayName(e.currentTarget.value)}
        error={errs.display_name}
        required
        autoComplete="name"
      />
      <PasswordInput
        label={t("setup.password")}
        description={t("setup.passwordHelp")}
        value={password}
        onChange={(e) => setPassword(e.currentTarget.value)}
        error={errs.password}
        required
        autoComplete="new-password"
      />
      <TextInput
        label={t("setup.agentName")}
        description={t("setup.agentNameHelp")}
        value={agentName}
        onChange={(e) => setAgentName(e.currentTarget.value)}
        error={errs.agent_name}
        required
      />
      <Select
        label={t("setup.language")}
        value={locale}
        data={locales.map((l) => ({ value: l, label: localeNames[l] }))}
        onChange={(v) => {
          if (!v) return;
          setLocale(v);
          setLocaleCookie(v);
          router.refresh();
        }}
        allowDeselect={false}
      />
      <Button type="submit" loading={pending} mt="xs">
        {t("invite.create")}
      </Button>
    </form>
  );
}
