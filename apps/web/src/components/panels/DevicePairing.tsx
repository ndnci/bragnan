"use client";

import { Alert, Button, SegmentedControl, TextInput } from "@mantine/core";
import { IconCircleCheck, IconCopy, IconDeviceMobilePlus } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import QRCode from "qrcode";
import { useEffect, useState, type FormEvent } from "react";
import { useCancelPairing, useCreatePairing, usePairing, type NewDevicePairing } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useNotify } from "./ui";

type Kind = "mobile" | "extension" | "cli";

/** Pair a phone, browser extension or command line with a one-time code (B-013). */
export function DevicePairing() {
  const t = useTranslations("pairing");
  const [open, setOpen] = useState(false);
  const [created, setCreated] = useState<NewDevicePairing | null>(null);

  if (created) return <Waiting created={created} onClose={() => setCreated(null)} />;
  if (!open)
    return (
      <Button
        size="xs"
        variant="light"
        className="self-start"
        leftSection={<IconDeviceMobilePlus size={14} aria-hidden="true" />}
        onClick={() => setOpen(true)}
      >
        {t("open")}
      </Button>
    );
  return (
    <Start
      onCreated={(c) => {
        setOpen(false);
        setCreated(c);
      }}
      onCancel={() => setOpen(false)}
    />
  );
}

function Start({ onCreated, onCancel }: { onCreated: (c: NewDevicePairing) => void; onCancel: () => void }) {
  const t = useTranslations("pairing");
  const tc = useTranslations();
  const create = useCreatePairing();
  const [kind, setKind] = useState<Kind>("mobile");
  const [label, setLabel] = useState("");

  const submit = (e: FormEvent) => {
    e.preventDefault();
    create.mutate({ kind, label: label.trim() || null }, { onSuccess: onCreated });
  };

  return (
    <form
      className="flex flex-col gap-3 rounded-2xl border border-line bg-bg p-4"
      onSubmit={submit}
      aria-label={t("title")}
    >
      <h3 className="m-0 text-[15px] font-semibold">{t("title")}</h3>
      <SegmentedControl
        size="xs"
        value={kind}
        onChange={(v) => setKind(v as Kind)}
        aria-label={t("kind")}
        data={(["mobile", "extension", "cli"] as const).map((k) => ({ value: k, label: t(`kinds.${k}`) }))}
      />
      <TextInput
        size="xs"
        label={t("label")}
        description={t("labelHelp")}
        maxLength={120}
        value={label}
        onChange={(e) => setLabel(e.currentTarget.value)}
      />
      {create.error && (
        <Alert color="red" variant="light">
          {errorMessage(create.error, tc)}
        </Alert>
      )}
      <div className="flex gap-2">
        <Button size="xs" type="submit" loading={create.isPending}>
          {t("create")}
        </Button>
        <Button size="xs" variant="default" onClick={onCancel}>
          {tc("common.cancel")}
        </Button>
      </div>
    </form>
  );
}

function useSecondsLeft(until: string) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, []);
  return Math.max(0, Math.round((new Date(until).getTime() - now) / 1000));
}

function Waiting({ created, onClose }: { created: NewDevicePairing; onClose: () => void }) {
  const t = useTranslations("pairing");
  const notify = useNotify();
  const status = usePairing(created.pairing.id);
  const cancel = useCancelPairing();
  const [qr, setQr] = useState<string | null>(null);
  const left = useSecondsLeft(created.pairing.expires_at);
  const done = Boolean(status.data?.consumed_at);

  useEffect(() => {
    let live = true;
    void QRCode.toDataURL(created.link, { margin: 1, width: 200 }).then((url) => {
      if (live) setQr(url);
    });
    return () => {
      live = false;
    };
  }, [created.link]);

  if (done)
    return (
      <Alert
        variant="light"
        color="teal"
        icon={<IconCircleCheck size={16} aria-hidden="true" />}
        withCloseButton
        closeButtonLabel={t("close")}
        onClose={onClose}
      >
        {t("paired")}
      </Alert>
    );

  const expired = left === 0;
  return (
    <section
      className="flex flex-col gap-3 rounded-2xl border border-line bg-bg p-4"
      aria-labelledby="pairing-waiting"
    >
      <h3 id="pairing-waiting" className="m-0 text-[15px] font-semibold">
        {t(`kinds.${created.pairing.kind as Kind}`)}
      </h3>
      {expired ? (
        <p className="m-0 text-sm text-muted">{t("expired")}</p>
      ) : (
        <>
          <p className="m-0 text-sm text-ink">{t(`steps.${created.pairing.kind as Kind}`)}</p>
          <div className="flex flex-wrap items-start gap-4">
            {qr && (
              // A data URL generated in the browser; nothing is fetched.
              // eslint-disable-next-line @next/next/no-img-element
              <img src={qr} alt={t("qrAlt")} width={200} height={200} className="rounded-lg bg-white" />
            )}
            <dl className="m-0 flex min-w-0 flex-1 flex-col gap-2 text-sm">
              <dt className="text-xs text-muted">{t("server")}</dt>
              <dd className="m-0 break-all">{created.url}</dd>
              <dt className="text-xs text-muted">{t("code")}</dt>
              <dd className="m-0 flex items-center gap-2">
                <code
                  className="break-all rounded-lg border border-line bg-surface px-2 py-1"
                  data-testid="pairing-code"
                >
                  {created.code}
                </code>
                <Button
                  size="compact-xs"
                  variant="subtle"
                  aria-label={t("copyCode")}
                  onClick={() =>
                    void navigator.clipboard.writeText(created.code).then(
                      () => notify.saved(t("copied")),
                      () => notify.warn(t("copyFailed")),
                    )
                  }
                >
                  <IconCopy size={14} aria-hidden="true" />
                </Button>
              </dd>
              <dt className="text-xs text-muted">{t("fingerprint")}</dt>
              <dd className="m-0 break-all font-mono text-xs">{created.fingerprint}</dd>
            </dl>
          </div>
          <p className="m-0 text-xs text-muted" aria-live="polite">
            {t("waiting", { minutes: Math.floor(left / 60), seconds: String(left % 60).padStart(2, "0") })}
          </p>
        </>
      )}
      <Button
        size="xs"
        variant="default"
        className="self-start"
        loading={cancel.isPending}
        onClick={() => {
          if (expired) onClose();
          else cancel.mutate(created.pairing.id, { onSettled: onClose });
        }}
      >
        {expired ? t("close") : t("cancel")}
      </Button>
    </section>
  );
}
