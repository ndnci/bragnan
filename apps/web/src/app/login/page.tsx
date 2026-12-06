"use client";

import { Alert, Button, PasswordInput, TextInput } from "@mantine/core";
import { ApiError, unwrap } from "@bragnan/sdk";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useEffect, useState, type FormEvent } from "react";
import { AuthShell } from "@/components/AuthShell";
import { api, keys, useSetupStatus } from "@/lib/api";
import { errorMessage } from "@/lib/errors";

export default function LoginPage() {
  const t = useTranslations();
  const router = useRouter();
  const qc = useQueryClient();
  const status = useSetupStatus();
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  // Set once the password is right and a second factor is needed.
  const [challenge, setChallenge] = useState<string | null>(null);
  const [useRecovery, setUseRecovery] = useState(false);
  const [code, setCode] = useState("");

  useEffect(() => {
    if (status.data && !status.data.initialized) router.replace("/setup");
  }, [status.data, router]);

  const signedIn = async () => {
    await qc.invalidateQueries({ queryKey: keys.me });
    router.replace("/");
  };

  const back = () => {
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

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setPending(true);
    setMessage(null);
    try {
      const res = await unwrap(api.POST("/api/v1/auth/login", { body: { email, password, client: "web" } }));
      if (res.status === "second_factor_required" && res.challenge) {
        setPassword("");
        setCode("");
        setChallenge(res.challenge);
        return;
      }
      await signedIn();
    } catch (err) {
      setMessage(
        err instanceof ApiError && err.status === 401 ? t("errors.invalidCredentials") : errorMessage(err, t),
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
          {message && (
            <Alert color="red" variant="light" role="alert">
              {message}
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

  return (
    <AuthShell title={t("login.title")} subtitle={t("login.subtitle")}>
      <form onSubmit={submit} className="flex flex-col gap-3">
        {message && (
          <Alert color="red" variant="light" role="alert">
            {message}
          </Alert>
        )}
        <TextInput
          label={t("login.email")}
          type="email"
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
        <Button type="submit" loading={pending} mt="xs">
          {t("login.submit")}
        </Button>
      </form>
    </AuthShell>
  );
}
