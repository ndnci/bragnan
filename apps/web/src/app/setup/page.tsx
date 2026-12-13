"use client";

import { Alert, Anchor, Button, PasswordInput, Select, TextInput } from "@mantine/core";
import { ApiError, unwrap } from "@bragnan/sdk";
import { localeNames, locales } from "@bragnan/i18n";
import { useLocale, useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useEffect, useState, useSyncExternalStore, type FormEvent } from "react";
import { AuthShell } from "@/components/AuthShell";
import { api, useOidcStatus, useSetupStatus } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { setLocaleCookie } from "@/lib/locale";

let capturedToken: string | undefined;
let capturedOutcome: string | undefined;
/**
 * Reads the URL fragment once (the fragment is never sent to servers): the one-time token of a
 * setup link, or how a sign-in at the provider ended.
 */
function capture() {
  if (capturedToken !== undefined) return;
  const p = new URLSearchParams(window.location.hash.slice(1));
  capturedToken = p.get("token") ?? "";
  capturedOutcome = p.get("oidc") ?? "";
}
function fragmentToken(): string {
  capture();
  return capturedToken ?? "";
}
function fragmentOutcome(): string {
  capture();
  return capturedOutcome ?? "";
}
const noopSubscribe = () => () => {};

export default function SetupPage() {
  const t = useTranslations();
  const router = useRouter();
  const currentLocale = useLocale();
  const status = useSetupStatus();
  const oidc = useOidcStatus();
  const outcome = useSyncExternalStore(noopSubscribe, fragmentOutcome, () => "");
  const [withLink, setWithLink] = useState(false);
  const initialToken = useSyncExternalStore(noopSubscribe, fragmentToken, () => "");
  const [tokenInput, setToken] = useState<string | null>(null);
  const token = tokenInput ?? initialToken;
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [locale, setLocale] = useState(currentLocale);
  const [error, setError] = useState<unknown>(null);
  const [pending, setPending] = useState(false);

  // Remove the token, or the provider's answer, from the address bar once captured.
  useEffect(() => {
    if ((initialToken || outcome) && window.location.hash)
      history.replaceState(null, "", window.location.pathname);
  }, [initialToken, outcome]);

  if (status.data?.initialized) {
    return (
      <AuthShell title={t("setup.title")} subtitle={t("setup.alreadyInitialized")}>
        <Button fullWidth onClick={() => router.replace("/login")}>
          {t("setup.goToLogin")}
        </Button>
      </AuthShell>
    );
  }

  // The instance was created for someone who signs in at the provider: no form, no setup link.
  if (oidc.data?.owner_sign_in && !withLink && !initialToken) {
    return (
      <AuthShell title={t("setup.title")} subtitle={t("setup.ownerIntro")}>
        <div className="flex flex-col gap-3">
          {outcome && (
            <Alert color="red" variant="light">
              {t(outcome === "no_account" ? "setup.notTheOwner" : "login.oidcFailed")}
            </Alert>
          )}
          {/* A full navigation: the provider's page, then back through the API. */}
          <Button component="a" href="/api/v1/auth/oidc/start" fullWidth>
            {t("login.continueWith", { name: oidc.data.name ?? "" })}
          </Button>
          <Anchor component="button" type="button" size="sm" c="dimmed" onClick={() => setWithLink(true)}>
            {t("setup.useLink")}
          </Anchor>
        </div>
      </AuthShell>
    );
  }

  const errs = fieldErrors(error, t);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setPending(true);
    setError(null);
    try {
      await unwrap(
        api.POST("/api/v1/setup/bootstrap", {
          body: {
            token: token.trim(),
            email,
            password,
            display_name: displayName,
            locale,
            timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC",
          },
        }),
      );
      setLocaleCookie(locale);
      router.replace("/");
      router.refresh();
    } catch (err) {
      setError(err);
    } finally {
      setPending(false);
    }
  };

  const topError =
    error instanceof ApiError && error.status === 401
      ? t("errors.invalidSetupToken")
      : error
        ? errorMessage(error, t)
        : null;

  return (
    <AuthShell title={t("setup.title")} subtitle={t("setup.subtitle")}>
      <form onSubmit={submit} className="flex flex-col gap-3" noValidate>
        {topError && (
          <Alert color="red" variant="light">
            {topError}
          </Alert>
        )}
        <PasswordInput
          label={t("setup.token")}
          description={t("setup.tokenHelp")}
          value={token}
          onChange={(e) => setToken(e.currentTarget.value)}
          required
          autoComplete="off"
        />
        <TextInput
          label={t("setup.displayName")}
          value={displayName}
          onChange={(e) => setDisplayName(e.currentTarget.value)}
          error={errs.display_name}
          required
          autoComplete="name"
        />
        <TextInput
          label={t("setup.email")}
          type="email"
          value={email}
          onChange={(e) => setEmail(e.currentTarget.value)}
          error={errs.email}
          required
          autoComplete="email"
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
          {t("setup.submit")}
        </Button>
      </form>
    </AuthShell>
  );
}
