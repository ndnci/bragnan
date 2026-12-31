"use client";

import { Button, Divider, PasswordInput, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { ApiError, getPasskey, passkeysSupported, unwrap } from "@bragnan/sdk";
import { IconKey } from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useEffect, useState, useSyncExternalStore, type FormEvent } from "react";
import { AuthShell } from "@/components/AuthShell";
import { SubmitButton } from "@/components/Explain";
import { OutsideCheck } from "@/components/OutsideCheck";
import { api, keys, useOidcStatus, useSetupStatus } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { keepNext, takeNext } from "@/lib/nextPage";
import { afterSignIn } from "@/lib/routes";
import { aboutCheck, useRobotCheck } from "@/lib/useRobotCheck";

type Fragment = { challenge?: string; oidc?: "no_account" | "failed" };
const EMPTY: Fragment = {};
let captured: Fragment | undefined;
/**
 * Coming back from the sign-in provider, the outcome is in the URL fragment (never sent to a
 * server): a second-factor challenge or why it did not work. Read once, then removed from the
 * address bar.
 */
function readFragment(): Fragment {
  if (window.location.hash.length > 1) {
    const p = new URLSearchParams(window.location.hash.slice(1));
    const oidc = p.get("oidc");
    captured = {
      challenge: p.get("challenge")?.startsWith("bgc_") ? (p.get("challenge") ?? undefined) : undefined,
      oidc: oidc ? (oidc === "no_account" ? "no_account" : "failed") : undefined,
    };
    history.replaceState(null, "", window.location.pathname + window.location.search);
  }
  return captured ?? EMPTY;
}

/** The address asked for before signing in, when there is one (`?next=`). */
function asked(): string | null {
  const next = afterSignIn(new URLSearchParams(window.location.search).get("next"));
  return next === "/" ? null : next;
}
const noopSubscribe = () => () => {};

export default function LoginPage() {
  const t = useTranslations();
  const router = useRouter();
  const qc = useQueryClient();
  const status = useSetupStatus();
  const oidc = useOidcStatus();
  /** The company directory whose names and passwords also open an account here. */
  const directory = oidc.data?.directory ?? null;
  const passkeys = useSyncExternalStore(noopSubscribe, passkeysSupported, () => false);
  const fragment = useSyncExternalStore(noopSubscribe, readFragment, () => EMPTY);
  // What came back from the provider counts until the person does something else.
  const [fragmentUsed, setFragmentUsed] = useState(false);
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  // Set once the password is right and a second factor is needed.
  const [ownChallenge, setChallenge] = useState<string | null>(null);
  const challenge = ownChallenge ?? (fragmentUsed ? null : (fragment.challenge ?? null));
  const fragmentMessage =
    fragmentUsed || !fragment.oidc
      ? null
      : t(fragment.oidc === "no_account" ? "login.oidcNoAccount" : "login.oidcFailed");
  const shownMessage = message ?? fragmentMessage;
  const forgetFragment = () => {
    setFragmentUsed(true);
    captured = undefined;
  };
  const robots = useRobotCheck();
  const [useRecovery, setUseRecovery] = useState(false);
  const [code, setCode] = useState("");

  useEffect(() => {
    // What the provider answered goes along: the setup page explains it.
    if (status.data && !status.data.initialized)
      router.replace(fragment.oidc ? `/setup#oidc=${fragment.oidc}` : "/setup");
  }, [status.data, router, fragment.oidc]);

  const signedIn = async () => {
    captured = undefined;
    await qc.invalidateQueries({ queryKey: keys.me });
    router.replace(asked() ?? takeNext() ?? "/");
  };

  const back = () => {
    forgetFragment();
    setChallenge(null);
    setUseRecovery(false);
    setCode("");
  };

  const verify = async (e: FormEvent) => {
    e.preventDefault();
    if (!challenge) return;
    setPending(true);
    setMessage(null);
    try {
      const body = useRecovery ? { challenge, recovery_code: code } : { challenge, code };
      await unwrap(api.POST("/api/v1/auth/login/second-factor", { body }));
      await signedIn();
    } catch (err) {
      if (err instanceof ApiError && err.status === 401) {
        back();
        setMessage(t("login.expired"));
      } else if (err instanceof ApiError && err.status === 422) {
        setMessage(t(useRecovery ? "login.wrongRecovery" : "login.wrongCode"));
      } else {
        setMessage(errorMessage(err, t));
      }
    } finally {
      setPending(false);
    }
  };

  const withPasskey = async () => {
    forgetFragment();
    setPending(true);
    setMessage(null);
    try {
      const options = await unwrap(api.POST("/api/v1/auth/passkey/options", { body: { client: "web" } }));
      const credential = await getPasskey(options as Record<string, unknown>);
      await unwrap(api.POST("/api/v1/auth/passkey", { body: { credential } }));
      await signedIn();
    } catch (err) {
      // Closing the browser's dialog is not an error worth showing.
      if (err instanceof DOMException && err.name === "NotAllowedError") return;
      setMessage(
        err instanceof ApiError && err.status === 401 ? t("login.passkeyRefused") : errorMessage(err, t),
      );
    } finally {
      setPending(false);
    }
  };

  /** Signs in, with the answer to the check against robots when there is one to give. */
  const enter = async () => {
    const check = await robots.take();
    return unwrap(api.POST("/api/v1/auth/login", { body: { email, password, client: "web", check } }));
  };

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    forgetFragment();
    setPending(true);
    setMessage(null);
    try {
      const res = await enter().catch(async (err: unknown) => {
        if (!aboutCheck(err)) throw err;
        // It was not known to be needed for this account. Bragnan's own asks nothing of the person: once more, by itself.
        const asked = await robots.again(true);
        if (asked?.service !== "own") throw err;
        return enter();
      });
      if (res.status === "second_factor_required" && res.challenge) {
        setPassword("");
        setCode("");
        setChallenge(res.challenge);
        return;
      }
      await signedIn();
    } catch (err) {
      // An answer works once, and one more wrong password may be what makes the check needed.
      if (!aboutCheck(err)) void robots.again();
      const refused = err instanceof ApiError && err.status === 401;
      const stranger = err instanceof ApiError && err.fields.some((f) => f.code === "no_account");
      setMessage(
        aboutCheck(err)
          ? t("robotCheck.first")
          : refused
            ? t(directory ? "login.directoryRefused" : "errors.invalidCredentials")
            : stranger
              ? t("login.directoryNoAccount", { name: directory ?? "" })
              : errorMessage(err, t),
      );
    } finally {
      setPending(false);
    }
  };

  if (challenge) {
    return (
      <AuthShell
        title={t("login.secondFactorTitle")}
        subtitle={t(useRecovery ? "login.recoveryHelp" : "login.codeHelp")}
      >
        <form onSubmit={verify} className="flex flex-col gap-3" aria-label={t("login.secondFactorTitle")}>
          {shownMessage && (
            <Alert color="red" variant="light" role="alert">
              {shownMessage}
            </Alert>
          )}
          {useRecovery ? (
            <TextInput
              key="recovery"
              label={t("login.recoveryLabel")}
              value={code}
              onChange={(e) => setCode(e.currentTarget.value)}
              required
              autoFocus
              autoComplete="off"
              spellCheck={false}
            />
          ) : (
            <TextInput
              key="code"
              label={t("login.codeLabel")}
              value={code}
              onChange={(e) => setCode(e.currentTarget.value.replace(/\D/g, "").slice(0, 6))}
              required
              autoFocus
              inputMode="numeric"
              autoComplete="one-time-code"
              pattern="[0-9]{6}"
            />
          )}
          <Button type="submit" loading={pending} mt="xs">
            {t("login.verify")}
          </Button>
          <div className="-mx-2 flex flex-wrap justify-between gap-2">
            <Button
              variant="subtle"
              size="xs"
              px={8}
              onClick={() => {
                setUseRecovery((v) => !v);
                setCode("");
                setMessage(null);
              }}
            >
              {t(useRecovery ? "login.useCode" : "login.useRecovery")}
            </Button>
            <Button variant="subtle" size="xs" px={8} color="gray" onClick={back}>
              {t("login.back")}
            </Button>
          </div>
        </form>
      </AuthShell>
    );
  }

  // The account of who hosts this instance comes first: most people here have no password of their own.
  const hosted = oidc.data?.first ?? false;
  // A full navigation: the provider's page, then back through the API.
  const continueWith = (way: "oidc" | "saml", name: string) => (
    <Button
      component="a"
      href={`/api/v1/auth/${way}/start`}
      variant={hosted && way === "oidc" ? "filled" : "default"}
      fullWidth
      onClick={() => keepNext(asked())}
    >
      {t("login.continueWith", { name })}
    </Button>
  );
  const provider = oidc.data?.enabled ? continueWith("oidc", oidc.data.name ?? "") : null;
  const company = oidc.data?.saml ? continueWith("saml", oidc.data.saml) : null;

  return (
    <AuthShell title={t("login.title")} subtitle={t("login.subtitle")}>
      {hosted && provider && (
        <>
          {provider}
          <Divider my="md" label={t("login.or")} labelPosition="center" />
        </>
      )}
      <form onSubmit={submit} className="flex flex-col gap-3">
        {shownMessage && (
          <Alert color="red" variant="light" role="alert">
            {shownMessage}
          </Alert>
        )}
        <TextInput
          label={t(directory ? "login.emailOrName" : "login.email")}
          description={directory ? t("login.directoryHelp", { name: directory }) : undefined}
          type={directory ? "text" : "email"}
          autoCapitalize="none"
          spellCheck={false}
          value={email}
          onChange={(e) => setEmail(e.currentTarget.value)}
          required
          autoComplete="username"
        />
        <PasswordInput
          label={t("login.password")}
          value={password}
          onChange={(e) => setPassword(e.currentTarget.value)}
          required
          autoComplete="current-password"
        />
        {robots.outside && !robots.failed && (
          <OutsideCheck
            key={robots.outside.round}
            service={robots.outside.service}
            siteKey={robots.outside.siteKey}
            onAnswer={robots.setAnswer}
            onFailed={robots.setBroken}
          />
        )}
        {robots.outside && robots.failed && (
          <Alert color="yellow" variant="light">
            <div className="flex flex-col items-start gap-2">
              {t("robotCheck.failed")}
              <Button size="xs" variant="default" onClick={() => void robots.again(true)}>
                {t("common.retry")}
              </Button>
            </div>
          </Alert>
        )}
        {robots.own && pending && (
          <p role="status" className="m-0 text-[13px] text-muted">
            {t("robotCheck.working")}
          </p>
        )}
        <SubmitButton
          fullWidth
          variant={hosted ? "default" : "filled"}
          loading={pending}
          disabled={robots.waiting}
          reason={t("robotCheck.first")}
          mt="xs"
        >
          {t("login.submit")}
        </SubmitButton>
      </form>
      {(passkeys || company || (provider && !hosted)) && (
        <>
          <Divider my="md" label={t("login.or")} labelPosition="center" />
          <div className="flex flex-col gap-2">
            {passkeys && (
              <Button
                variant="default"
                fullWidth
                loading={pending}
                leftSection={<IconKey size={16} aria-hidden="true" />}
                onClick={() => void withPasskey()}
              >
                {t("login.withPasskey")}
              </Button>
            )}
            {!hosted && provider}
            {company}
          </div>
        </>
      )}
    </AuthShell>
  );
}
