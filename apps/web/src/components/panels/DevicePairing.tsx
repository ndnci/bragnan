"use client";

import { Alert, Button, SegmentedControl, TextInput, Tooltip } from "@mantine/core";
import { IconCircleCheck, IconCopy, IconDeviceMobilePlus, IconExternalLink } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import QRCode from "qrcode";
import { useCallback, useEffect, useState, type FormEvent } from "react";
import { useCancelPairing, useCreatePairing, usePairing, type NewDevicePairing } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { Command } from "../Copy";
import { GuideLink } from "../Explain";
import { FormActions, FormModal } from "../FormModal";
import { useNotify } from "./ui";

type Kind = "mobile" | "extension" | "cli" | "desktop" | "computer";

/** Pair a phone, computer, browser extension or terminal with a one-time code (B-013). */
export function DevicePairing() {
  const t = useTranslations("pairing");
  const [open, setOpen] = useState(false);
  const [created, setCreated] = useState<NewDevicePairing | null>(null);
  const [live, setLive] = useState(false);
  const cancel = useCancelPairing();
  const ended = useCallback(() => setLive(false), []);
  const close = () => {
    setOpen(false);
    // The code leaves the screen: nobody can use it any more.
    if (created && live) cancel.mutate(created.pairing.id);
    setLive(false);
  };

  return (
    <>
      <Button
        size="xs"
        leftSection={<IconDeviceMobilePlus size={14} aria-hidden="true" />}
        onClick={() => {
          setCreated(null);
          setOpen(true);
        }}
      >
        {t("open")}
      </Button>
      <FormModal opened={open} onClose={close} title={t("title")} guarded={live}>
        {created ? (
          <Waiting created={created} onEnded={ended} onClose={close} />
        ) : (
          <Start
            onCreated={(c) => {
              setCreated(c);
              setLive(true);
            }}
            onCancel={close}
          />
        )}
      </FormModal>
    </>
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
    <form className="flex flex-col gap-3" onSubmit={submit} aria-label={t("title")}>
      <SegmentedControl
        size="xs"
        value={kind}
        onChange={(v) => setKind(v as Kind)}
        aria-label={t("kind")}
        data={(["mobile", "desktop", "extension", "cli"] as const).map((k) => ({
          value: k,
          label: t(`kinds.${k}`),
        }))}
      />
      {kind === "desktop" && (
        <>
          <p className="m-0 text-sm text-ink">{t("desktopHelp")}</p>
          <GuideLink page="docs/guide/desktop#install-it" />
        </>
      )}
      <TextInput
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
      <FormActions onCancel={onCancel}>
        <Button type="submit" loading={create.isPending}>
          {t("create")}
        </Button>
      </FormActions>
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

/** Shows the code until the device has used it, or it runs out. */
export function Waiting({
  created,
  onEnded,
  onClose,
  paired,
}: {
  created: NewDevicePairing;
  /** The code was used or ran out: there is nothing left to cancel. */
  onEnded: () => void;
  onClose: () => void;
  /** Said once the device is paired, when the list of devices is not on the screen. */
  paired?: string;
}) {
  const t = useTranslations("pairing");
  const tc = useTranslations();
  const notify = useNotify();
  const status = usePairing(created.pairing.id);
  const [qr, setQr] = useState<string | null>(null);
  const left = useSecondsLeft(created.pairing.expires_at);
  const done = Boolean(status.data?.consumed_at);
  const expired = left === 0;
  const command = { cli: "bragnan pair", computer: "bragnan computer connect" }[created.pairing.kind];
  const desktop = created.pairing.kind === "desktop";

  useEffect(() => {
    if (done || expired) onEnded();
  }, [done, expired, onEnded]);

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
      <div className="flex flex-col gap-3">
        <Alert variant="light" color="teal" icon={<IconCircleCheck size={16} aria-hidden="true" />}>
          {paired ?? t("paired")}
        </Alert>
        <Button className="self-end" onClick={onClose}>
          {tc("common.done")}
        </Button>
      </div>
    );

  return (
    <section className="flex flex-col gap-3" aria-labelledby="pairing-waiting">
      <h3 id="pairing-waiting" className="m-0 text-[15px] font-semibold">
        {t(`kinds.${created.pairing.kind as Kind}`)}
      </h3>
      {expired ? (
        <p className="m-0 text-sm text-muted">{t("expired")}</p>
      ) : (
        <>
          <p className="m-0 text-sm text-ink">{t(`steps.${created.pairing.kind as Kind}`)}</p>
          {command && (
            <>
              <Command>{`${command} '${created.link}'`}</Command>
              <p className="m-0 text-xs text-muted">{t("install")}</p>
              <GuideLink page="docs/guide/terminal#install-it" />
            </>
          )}
          {desktop && (
            <Button
              component="a"
              href={created.link}
              leftSection={<IconExternalLink size={16} aria-hidden="true" />}
            >
              {t("openApp")}
            </Button>
          )}
          <div className="flex flex-wrap items-start gap-4">
            {qr && !command && !desktop && (
              // A data URL generated in the browser; nothing is fetched.
              // eslint-disable-next-line @next/next/no-img-element
              <img src={qr} alt={t("qrAlt")} width={200} height={200} className="rounded-lg bg-white" />
            )}
            <dl className="m-0 flex words flex-col gap-2 text-sm">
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
                <Tooltip label={t("copyCode")}>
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
                </Tooltip>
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
      <Button variant="default" className="self-end" onClick={onClose}>
        {expired ? t("close") : t("cancel")}
      </Button>
    </section>
  );
}
