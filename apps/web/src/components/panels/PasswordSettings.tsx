"use client";

import { Button, PasswordInput } from "@mantine/core";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { useMe, useSetPassword } from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useNotify } from "./ui";

/**
 * What to say under a field that asks for the account password when the account has none yet
 * (it was made by the sign-in provider): choosing one comes first. `undefined` otherwise.
 */
export function useNoPasswordNote(): string | undefined {
  const t = useTranslations("password");
  const me = useMe();
  return me.data?.user.has_password === false ? t("needed") : undefined;
}

/** The account password: change it, or choose the first one. */
export function PasswordSettings() {
  const t = useTranslations("password");
  const tc = useTranslations();
  const me = useMe();
  const set = useSetPassword();
  const notify = useNotify();
  const [open, setOpen] = useState(false);
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  if (!me.data) return null;
  // Anything but a plain "no" (an older server, the recorded demo) is an account with a password.
  const has = me.data.user.has_password !== false;
  const errs = fieldErrors(set.error, tc);
  // The first password is only accepted shortly after signing in.
  const stale = set.error instanceof ApiError && set.error.status === 403;
  const other = set.error && !errs.current_password && !errs.password;
  const close = () => {
    setOpen(false);
    setCurrent("");
    setNext("");
    set.reset();
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    set.mutate(
      { current_password: has ? current : undefined, new_password: next },
      {
        onSuccess: () => {
          notify.saved(t("saved"));
          close();
        },
      },
    );
  };

  return (
    <section
      className="flex flex-col gap-4 rounded-2xl border border-line bg-bg p-4"
      aria-labelledby="account-password"
    >
      <h3 id="account-password" className="m-0 text-[15px] font-semibold">
        {t("title")}
      </h3>
      <p className="m-0 text-sm text-muted">{t(has ? "intro" : "none")}</p>
      {open ? (
        <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t(has ? "change" : "choose")}>
          {has && (
            <PasswordInput
              size="xs"
              label={t("current")}
              autoComplete="current-password"
              required
              value={current}
              onChange={(e) => setCurrent(e.currentTarget.value)}
              error={errs.current_password}
            />
          )}
          <PasswordInput
            size="xs"
            label={t("new")}
            description={tc("setup.passwordHelp")}
            autoComplete="new-password"
            required
            value={next}
            onChange={(e) => setNext(e.currentTarget.value)}
            error={
              errs.password ?? (stale ? t("signInAgain") : other ? errorMessage(set.error, tc) : undefined)
            }
          />
          <div className="flex gap-2">
            <Button size="xs" type="submit" loading={set.isPending} disabled={!next || (has && !current)}>
              {t(has ? "change" : "choose")}
            </Button>
            <Button size="xs" variant="default" onClick={close}>
              {tc("common.cancel")}
            </Button>
          </div>
        </form>
      ) : (
        <Button
          size="xs"
          variant={has ? "default" : "filled"}
          className="self-start"
          onClick={() => setOpen(true)}
        >
          {t(has ? "change" : "choose")}
        </Button>
      )}
    </section>
  );
}
