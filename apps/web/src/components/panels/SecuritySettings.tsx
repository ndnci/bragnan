"use client";

import { Alert, Button, PasswordInput, Skeleton, TextInput } from "@mantine/core";
import { IconAlertTriangle, IconCopy, IconDownload, IconShieldCheck } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import QRCode from "qrcode";
import { useEffect, useState, type FormEvent } from "react";
import {
  useDisableTwoFactor,
  useRecoveryCodes,
  useTwoFactor,
  useTwoFactorConfirm,
  useTwoFactorSetup,
  type TwoFactorProof,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { InfoBadge, SubmitButton } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { useNoPasswordNote } from "./PasswordSettings";
import { PanelSkeleton, useNotify } from "./ui";

const TITLES = { setup: "turnOn", regenerate: "newCodes", disable: "turnOff" } as const;

/** Security (B-008): two-step sign-in with an authenticator app and recovery codes. */
export function SecuritySettings() {
  const t = useTranslations("security");
  const format = useFormatter();
  const status = useTwoFactor();
  const [codes, setCodes] = useState<string[] | null>(null);
  const [open, setOpen] = useState(false);
  const [action, setAction] = useState<"setup" | "regenerate" | "disable">("setup");

  if (status.isLoading) return <PanelSkeleton />;
  const s = status.data;
  const done = (next: string[] | null) => {
    if (next) setCodes(next);
    else setOpen(false);
  };
  const start = (a: typeof action) => {
    setCodes(null);
    setAction(a);
    setOpen(true);
  };

  return (
    <section
      className="flex flex-col gap-4 rounded-2xl border border-line bg-bg p-4"
      aria-labelledby="two-factor"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 id="two-factor" className="m-0 text-[15px] font-semibold">
          {t("title")}
        </h3>
        <InfoBadge
          info={s?.enabled ? t("onInfo") : t("offWarning")}
          variant="light"
          color={s?.enabled ? "teal" : "gray"}
        >
          {s?.enabled ? t("on") : t("off")}
        </InfoBadge>
      </div>
      <p className="m-0 text-sm text-muted">{t("intro")}</p>

      {s?.enabled ? (
        <div className="flex flex-col gap-3">
          {s.enabled_at && (
            <p className="m-0 text-sm text-ink">
              {t("since", { date: format.dateTime(new Date(s.enabled_at), { dateStyle: "medium" }) })}
            </p>
          )}
          <p className={`m-0 text-sm ${s.recovery_codes_left <= 3 ? "text-warn" : "text-muted"}`}>
            {t("codesLeft", { count: s.recovery_codes_left })}
          </p>
          <div className="flex flex-wrap gap-2">
            <Button size="xs" variant="default" onClick={() => start("regenerate")}>
              {t("newCodes")}
            </Button>
            <Button size="xs" variant="light" color="red" onClick={() => start("disable")}>
              {t("turnOff")}
            </Button>
          </div>
        </div>
      ) : (
        <Button
          size="xs"
          className="self-start"
          leftSection={<IconShieldCheck size={14} aria-hidden="true" />}
          onClick={() => start("setup")}
        >
          {t("turnOn")}
        </Button>
      )}
      <FormModal
        opened={open}
        onClose={() => setOpen(false)}
        title={codes ? t("codesTitle") : t(TITLES[action])}
        guarded={codes !== null}
      >
        {codes ? (
          <RecoveryCodes codes={codes} onDone={() => setOpen(false)} />
        ) : action === "setup" ? (
          <Setup onDone={done} onCancel={() => setOpen(false)} />
        ) : (
          <Proof action={action} onDone={done} onCancel={() => setOpen(false)} />
        )}
      </FormModal>
    </section>
  );
}

function Setup({ onDone, onCancel }: { onDone: (codes: string[]) => void; onCancel: () => void }) {
  const noPassword = useNoPasswordNote();
  const t = useTranslations("security");
  const tc = useTranslations();
  const setup = useTwoFactorSetup();
  const confirm = useTwoFactorConfirm();
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [qr, setQr] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const secret = setup.data;

  useEffect(() => {
    if (!secret) return;
    let live = true;
    void QRCode.toDataURL(secret.uri, { margin: 1, width: 180 }).then((url) => {
      if (live) setQr(url);
    });
    return () => {
      live = false;
    };
  }, [secret]);

  const start = (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setup.mutate(password, {
      onSuccess: () => setPassword(""),
      onError: (err) => setError(fieldErrors(err, tc).password ?? errorMessage(err, tc)),
    });
  };

  const finish = (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    confirm.mutate(code, {
      onSuccess: (r) => onDone(r.codes),
      onError: (err) => setError(fieldErrors(err, tc).code ?? errorMessage(err, tc)),
    });
  };

  if (!secret) {
    return (
      <form className="flex flex-col gap-3" onSubmit={start} aria-label={t("turnOn")}>
        <PasswordInput
          label={t("password")}
          description={noPassword ?? t("passwordHelp")}
          autoComplete="current-password"
          required
          value={password}
          onChange={(e) => setPassword(e.currentTarget.value)}
          error={error}
        />
        <FormActions onCancel={onCancel}>
          <SubmitButton loading={setup.isPending} disabled={!password}>
            {t("next")}
          </SubmitButton>
        </FormActions>
      </form>
    );
  }

  return (
    <form className="flex flex-col gap-4" onSubmit={finish} aria-label={t("scanTitle")}>
      <ol className="m-0 flex list-decimal flex-col gap-1 ps-5 text-sm text-ink">
        <li>{t("step1")}</li>
        <li>{t("step2")}</li>
      </ol>
      <div className="flex flex-wrap items-center gap-4">
        {qr ? (
          // A data URL generated in the browser; nothing is fetched.
          // eslint-disable-next-line @next/next/no-img-element
          <img src={qr} alt={t("qrAlt")} width={180} height={180} className="rounded-lg bg-white" />
        ) : (
          <Skeleton height={180} width={180} radius="md" />
        )}
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <span className="text-xs text-muted">{t("manual")}</span>
          <code
            className="break-all rounded-lg border border-line bg-surface px-2 py-1 text-sm"
            data-testid="totp-secret"
          >
            {secret.secret.replace(/(.{4})/g, "$1 ").trim()}
          </code>
        </div>
      </div>
      <TextInput
        label={t("code")}
        inputMode="numeric"
        autoComplete="one-time-code"
        required
        value={code}
        onChange={(e) => setCode(e.currentTarget.value.replace(/\D/g, "").slice(0, 6))}
        error={error}
      />
      <FormActions onCancel={onCancel}>
        <SubmitButton loading={confirm.isPending} disabled={code.length !== 6} reason={t("codeNeeds")}>
          {t("confirm")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function Proof({
  action,
  onDone,
  onCancel,
}: {
  action: "regenerate" | "disable";
  onDone: (codes: string[] | null) => void;
  onCancel: () => void;
}) {
  const t = useTranslations("security");
  const tc = useTranslations();
  const notify = useNotify();
  const regenerate = useRecoveryCodes();
  const disable = useDisableTwoFactor();
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [recovery, setRecovery] = useState(false);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const pending = regenerate.isPending || disable.isPending;

  const submit = (e: FormEvent) => {
    e.preventDefault();
    setErrors({});
    const body: TwoFactorProof = recovery ? { password, recovery_code: code } : { password, code };
    const onError = (err: unknown) => {
      const f = fieldErrors(err, tc);
      setErrors(Object.keys(f).length ? f : { code: errorMessage(err, tc) });
    };
    if (action === "regenerate") {
      regenerate.mutate(body, { onSuccess: (r) => onDone(r.codes), onError });
    } else {
      disable.mutate(body, {
        onSuccess: () => {
          notify.saved(t("turnedOff"));
          onDone(null);
        },
        onError,
      });
    }
  };

  const title = action === "regenerate" ? t("newCodes") : t("turnOff");
  return (
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={title}>
      {action === "disable" && (
        <Alert variant="light" color="yellow" icon={<IconAlertTriangle size={16} aria-hidden="true" />}>
          {t("offWarning")}
        </Alert>
      )}
      <PasswordInput
        label={t("password")}
        autoComplete="current-password"
        required
        value={password}
        onChange={(e) => setPassword(e.currentTarget.value)}
        error={errors.password}
      />
      <TextInput
        key={recovery ? "recovery" : "code"}
        label={recovery ? t("recoveryCode") : t("code")}
        inputMode={recovery ? "text" : "numeric"}
        autoComplete={recovery ? "off" : "one-time-code"}
        required
        value={code}
        onChange={(e) =>
          setCode(recovery ? e.currentTarget.value : e.currentTarget.value.replace(/\D/g, "").slice(0, 6))
        }
        error={errors.code}
      />
      <Button
        size="compact-sm"
        variant="subtle"
        className="self-start"
        onClick={() => {
          setRecovery((v) => !v);
          setCode("");
        }}
      >
        {recovery ? t("useCode") : t("useRecovery")}
      </Button>
      <FormActions onCancel={onCancel}>
        <Button type="submit" loading={pending} color={action === "disable" ? "red" : undefined}>
          {title}
        </Button>
      </FormActions>
    </form>
  );
}

function RecoveryCodes({ codes, onDone }: { codes: string[]; onDone: () => void }) {
  const t = useTranslations("security");
  const notify = useNotify();
  const text = codes.join("\n");

  const download = () => {
    const url = URL.createObjectURL(new Blob([`${t("fileHeader")}\n\n${text}\n`], { type: "text/plain" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = "bragnan-recovery-codes.txt";
    a.click();
    URL.revokeObjectURL(url);
  };

  return (
    <div className="flex flex-col gap-3">
      <Alert variant="light" color="yellow" icon={<IconAlertTriangle size={16} aria-hidden="true" />}>
        {t("codesWarning")}
      </Alert>
      <ul
        className="m-0 grid list-none grid-cols-2 gap-2 rounded-xl border border-line bg-surface p-3 font-mono text-sm sm:grid-cols-5"
        aria-label={t("codesTitle")}
      >
        {codes.map((c) => (
          <li key={c}>{c}</li>
        ))}
      </ul>
      <div className="flex flex-wrap gap-2">
        <Button
          variant="default"
          leftSection={<IconCopy size={14} aria-hidden="true" />}
          onClick={() =>
            void navigator.clipboard.writeText(text).then(
              () => notify.saved(t("copied")),
              () => notify.warn(t("copyFailed")),
            )
          }
        >
          {t("copy")}
        </Button>
        <Button
          variant="default"
          leftSection={<IconDownload size={14} aria-hidden="true" />}
          onClick={download}
        >
          {t("download")}
        </Button>
        <Button onClick={onDone}>{t("saved")}</Button>
      </div>
    </div>
  );
}
