"use client";

import { Anchor, Button, PasswordInput, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { ApiError, unwrap } from "@bragnan/sdk";
import { useLocale, useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useState, useSyncExternalStore, type FormEvent } from "react";
import { NameFields } from "@/components/NameFields";
import { AuthShell } from "@/components/AuthShell";
import { ModePicker } from "@/components/ModePicker";
import { api, useOidcStatus, useSetupStatus } from "@/lib/api";
import type { AutonomyMode } from "@/lib/autonomy";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { setLocaleCookie } from "@/lib/locale";
import { setupLink } from "@/lib/setupLink";

export default function SetupPage() {
  const t = useTranslations();
  const router = useRouter();
  const status = useSetupStatus();
  const oidc = useOidcStatus();
  const link = useSyncExternalStore(setupLink.subscribe, setupLink.get, setupLink.getServer);
  const { token: initialToken, outcome } = link;
  const [withLink, setWithLink] = useState(false);
  // Typed by hand, until another link is opened in this tab.
  const [typed, setTyped] = useState<{ over: string; token: string } | null>(null);
  const token = typed?.over === initialToken ? typed.token : initialToken;
  const [missing, setMissing] = useState(false);
  // The link that was opened holds it: the field is for who has none, or whose link is refused.
  const [refused, setRefused] = useState("");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [name, setName] = useState({ first: "", last: "" });
  const [picked, setPicked] = useState<AutonomyMode | null>(null);
  const locale = useLocale();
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
  // What the installer was told, until another mode is chosen here.
  const mode = picked ?? status.data?.install_mode ?? "careful";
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
            first_name: name.first,
            last_name: name.last,
            locale,
            timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC",
            mode,
          },
        }),
      );
      setupLink.forget();
      setLocaleCookie(locale);
      router.replace("/");
      router.refresh();
    } catch (err) {
      setError(err);
      if (err instanceof ApiError && err.status === 401) setRefused(initialToken);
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
        {(!initialToken || refused === initialToken) && (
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
        )}
        <NameFields name={name} onChange={setName} errors={errs} />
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
        <fieldset className="m-0 flex min-w-0 flex-col gap-2 border-0 p-0">
          <legend className="mb-1 p-0 text-sm font-semibold">{t("setup.mode")}</legend>
          <ModePicker value={mode} onChange={setPicked} stacked opensFeatures />
          <p className="m-0 text-xs text-muted">{t("autonomy.later")}</p>
        </fieldset>
        <Button type="submit" loading={pending} mt="xs">
          {t("setup.submit")}
        </Button>
      </form>
    </AuthShell>
  );
}
