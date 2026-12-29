"use client";

import { Button, PasswordInput } from "@mantine/core";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState, type FormEvent } from "react";
import { useMe, useSetPassword } from "@/lib/api";
import { errorMessage, fieldErrors, saidHere } from "@/lib/errors";
import { SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { Card, useNotify } from "./ui";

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
  const me = useMe();
  const [open, setOpen] = useState(false);
  if (!me.data) return null;
  // Anything but a plain "no" (an older server, the recorded demo) is an account with a password.
  const has = me.data.user.has_password !== false;
  return (
    <Card
      id="account-password"
      title={t("title")}
      intro={t(has ? "intro" : "none")}
      actions={
        <Button size="xs" variant={has ? "default" : "filled"} onClick={() => setOpen(true)}>
          {t(has ? "change" : "choose")}
        </Button>
      }
    >
      <FormModal opened={open} onClose={() => setOpen(false)} title={t(has ? "change" : "choose")}>
        <PasswordForm has={has} onDone={() => setOpen(false)} />
      </FormModal>
    </Card>
  );
}

function PasswordForm({ has: initial, onDone }: { has: boolean; onDone: () => void }) {
  const t = useTranslations("password");
  const tc = useTranslations();
  const set = useSetPassword();
  const notify = useNotify();
  // Choosing the first password gives the account one while this form is still on its way out.
  const [has] = useState(initial);
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const errs = fieldErrors(set.error, tc);
  // The first password is only accepted shortly after signing in.
  const stale = set.error instanceof ApiError && set.error.status === 403;
  if (stale) saidHere(set.error);
  const other = set.error && !errs.current_password && !errs.password;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    set.mutate(
      { current_password: has ? current : undefined, new_password: next },
      {
        onSuccess: () => {
          notify.saved(t("saved"));
          onDone();
        },
      },
    );
  };

  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t(has ? "change" : "choose")}>
      {has && (
        <PasswordInput
          data-autofocus
          label={t("current")}
          autoComplete="current-password"
          required
          value={current}
          onChange={(e) => setCurrent(e.currentTarget.value)}
          error={errs.current_password}
        />
      )}
      <PasswordInput
        label={t("new")}
        description={tc("setup.passwordHelp")}
        autoComplete="new-password"
        required
        value={next}
        onChange={(e) => setNext(e.currentTarget.value)}
        error={errs.password ?? (stale ? t("signInAgain") : other ? errorMessage(set.error, tc) : undefined)}
      />
      <FormActions onCancel={onDone}>
        <SubmitButton loading={set.isPending} disabled={!next || (has && !current)}>
          {t(has ? "change" : "choose")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
