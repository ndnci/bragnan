"use client";

import { Alert, Button, PasswordInput, Select, TextInput } from "@mantine/core";
import { ApiError, unwrap } from "@bragnan/sdk";
import { localeNames, locales } from "@bragnan/i18n";
import { useLocale, useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useEffect, useState, useSyncExternalStore, type FormEvent } from "react";
import { AuthShell } from "@/components/AuthShell";
import { api, useSetupStatus } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { setLocaleCookie } from "@/lib/locale";

let capturedToken: string | undefined;
/** Reads the one-time token from the URL fragment once (the fragment is never sent to servers). */
function fragmentToken(): string {
  if (capturedToken === undefined) {
    const match = window.location.hash.match(/token=([^&]+)/);
    capturedToken = match?.[1] ? decodeURIComponent(match[1]) : "";
  }
  return capturedToken;
}
const noopSubscribe = () => () => {};

export default function SetupPage() {
  const t = useTranslations();
  const router = useRouter();
  const currentLocale = useLocale();
  const status = useSetupStatus();
  const initialToken = useSyncExternalStore(noopSubscribe, fragmentToken, () => "");
  const [tokenInput, setToken] = useState<string | null>(null);
  const token = tokenInput ?? initialToken;
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [displayName, setDisplayName] = useState("");
  const [agentName, setAgentName] = useState("Bragnan");
  const [locale, setLocale] = useState(currentLocale);
  const [error, setError] = useState<unknown>(null);
  const [pending, setPending] = useState(false);

  // Remove the token from the address bar once captured.
  useEffect(() => {
    if (initialToken && window.location.hash) history.replaceState(null, "", window.location.pathname);
  }, [initialToken]);

  if (status.data?.initialized) {
    return (
      <AuthShell title={t("setup.title")} subtitle={t("setup.alreadyInitialized")}>
        <Button fullWidth onClick={() => router.replace("/login")}>
          {t("setup.goToLogin")}
        </Button>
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
            agent_name: agentName,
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
          {t("setup.submit")}
        </Button>
      </form>
    </AuthShell>
  );
}
