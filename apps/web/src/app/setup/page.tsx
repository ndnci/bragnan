"use client";

import { Alert, Anchor, Button, PasswordInput, Select, TextInput } from "@mantine/core";
import { ApiError, unwrap } from "@bragnan/sdk";
import { localeNames, locales } from "@bragnan/i18n";
import { useLocale, useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useState, useSyncExternalStore, type FormEvent } from "react";
import { AuthShell } from "@/components/AuthShell";
import { api, useOidcStatus, useSetupStatus } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { setLocaleCookie } from "@/lib/locale";
import { setupLink } from "@/lib/setupLink";

export default function SetupPage() {
  const t = useTranslations();
  const router = useRouter();
  const currentLocale = useLocale();
  const status = useSetupStatus();
  const oidc = useOidcStatus();
  const link = useSyncExternalStore(setupLink.subscribe, setupLink.get, setupLink.getServer);
  const { token: initialToken, outcome } = link;
  const [withLink, setWithLink] = useState(false);
  // Typed by hand, until another link is opened in this tab.
  const [typed, setTyped] = useState<{ over: string; token: string } | null>(null);
  const token = typed?.over === initialToken ? typed.token : initialToken;
  const [missing, setMissing] = useState(false);
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [locale, setLocale] = useState(currentLocale);
  const [error, setError] = useState<unknown>(null);
  const [pending, setPending] = useState(false);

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
    setError(null);
    // Not the server's "invalid or expired": no link was ever opened.
    setMissing(!token.trim());
    if (!token.trim()) return;
    setPending(true);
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
      setupLink.forget();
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
        {!initialToken && (
          <Alert color="accent" variant="light" title={t("setup.noLinkTitle")}>
            {t("setup.noLink")}
          </Alert>
        )}
        <PasswordInput
          label={t("setup.token")}
          description={t("setup.tokenHelp")}
          value={token}
          onChange={(e) => {
            setTyped({ over: initialToken, token: e.currentTarget.value });
            setMissing(false);
          }}
          error={missing ? t("setup.tokenMissing") : undefined}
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
          searchable={false}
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
