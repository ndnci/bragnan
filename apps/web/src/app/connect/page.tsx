"use client";

import { Button, Loader } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useTranslations } from "next-intl";
import { useRouter } from "next/navigation";
import { useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { AuthShell } from "@/components/AuthShell";
import { Waiting } from "@/components/panels/DevicePairing";
import { useCancelPairing, useCreatePairing, useMe, type NewDevicePairing } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { connectingOf, signInPath } from "@/lib/routes";
import { rememberThisComputer } from "@/lib/thisComputer";

const noopSubscribe = () => () => {};
const here = () => window.location.pathname + window.location.search;

/**
 * The desktop app opens this page in the browser, where the person is signed in (ADR-0143). Its link
 * goes back to the app with a code that works only with the secret the app kept.
 */
export default function ConnectPage() {
  const t = useTranslations("pairing.connect");
  const tc = useTranslations();
  const router = useRouter();
  const address = useSyncExternalStore(noopSubscribe, here, () => null);
  const asked = address === null ? null : connectingOf(address);
  const me = useMe();
  const create = useCreatePairing();
  const cancel = useCancelPairing();
  const [created, setCreated] = useState<NewDevicePairing | null>(null);
  const [live, setLive] = useState(false);
  const ended = useCallback(() => setLive(false), []);
  const signedOut = asked !== null && me.data === null;

  useEffect(() => {
    if (signedOut) router.replace(signInPath(address));
  }, [signedOut, address, router]);

  if (address !== null && !asked)
    return (
      <AuthShell title={t("title")} subtitle={t("invalid")}>
        <Button fullWidth component="a" href="/">
          {tc("common.back")}
        </Button>
      </AuthShell>
    );
  if (!asked || !me.data)
    return (
      <AuthShell title={t("title")} subtitle="">
        {me.error ? (
          <Alert color="red" variant="light">
            {errorMessage(me.error, tc)}
          </Alert>
        ) : (
          <Loader size="sm" />
        )}
      </AuthShell>
    );

  const connect = () =>
    create.mutate(
      { kind: "desktop", label: asked.name || null, challenge: asked.challenge },
      {
        onSuccess: (c) => {
          setCreated(c);
          setLive(true);
          // The browser asks before it opens the app; the button stays for a browser that does not.
          window.location.assign(c.link);
        },
      },
    );
  const leave = () => {
    // The code leaves the screen: nobody can use it any more.
    if (created && live) cancel.mutate(created.pairing.id);
    router.replace("/");
  };

  return (
    <AuthShell title={t("title")} subtitle={asked.name ? t("asks", { name: asked.name }) : t("asksUnnamed")}>
      {created ? (
        <Waiting
          created={created}
          onEnded={ended}
          onClose={leave}
          // The app that opened this page is on this computer.
          onPaired={rememberThisComputer}
          paired={t("connected")}
        />
      ) : (
        <div className="flex flex-col gap-3">
          <p className="m-0 text-sm font-medium text-ink">{t("account", { email: me.data.user.email })}</p>
          <p className="m-0 text-sm text-ink">{t("gives")}</p>
          <Alert variant="light" color="yellow">
            {t("careful")}
          </Alert>
          {create.error && (
            <Alert color="red" variant="light">
              {errorMessage(create.error, tc)}
            </Alert>
          )}
          <Button fullWidth loading={create.isPending} onClick={connect}>
            {t("connect")}
          </Button>
          <Button fullWidth variant="default" onClick={leave}>
            {tc("common.cancel")}
          </Button>
        </div>
      )}
    </AuthShell>
  );
}
