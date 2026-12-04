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

  useEffect(() => {
    if (status.data && !status.data.initialized) router.replace("/setup");
  }, [status.data, router]);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setPending(true);
    setMessage(null);
    try {
      const res = await unwrap(api.POST("/api/v1/auth/login", { body: { email, password, client: "web" } }));
      if (res.status === "second_factor_required") {
        setMessage(t("login.secondFactor"));
        return;
      }
      await qc.invalidateQueries({ queryKey: keys.me });
      router.replace("/");
    } catch (err) {
      setMessage(
        err instanceof ApiError && err.status === 401 ? t("errors.invalidCredentials") : errorMessage(err, t),
      );
    } finally {
      setPending(false);
    }
  };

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
