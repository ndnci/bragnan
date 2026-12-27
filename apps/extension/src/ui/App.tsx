/**
 * The extension's window: pairing when no instance is paired (in a tab, where the browser can ask
 * for access to the instance's address), otherwise sharing the page, and the list of instances.
 */
import { useCallback, useEffect, useMemo, useState } from "react";
import { browser } from "wxt/browser";
import { checkAddress, Session, type Instance } from "@bragnan/client";
import { createBragnanClient } from "@bragnan/sdk";
import { useTranslations } from "use-intl";
import { originPattern } from "../lib/clip";
import { I18n } from "./i18n";
import { Pair } from "./Pair";
import { Share } from "./Share";
import { InstanceList } from "./InstanceList";
import { AskHere } from "./AskHere";
import { HandsScreen } from "./Hands";
import { hands } from "../lib/hands";
import { target } from "../lib/page";
import { allowHttp, openPairing, params, store } from "./shared";

type Notice =
  | { kind: "signedOut"; host: string }
  | { kind: "moved"; host: string; url: string }
  | { kind: "untrusted"; host: string };

export function App() {
  const [ready, setReady] = useState(false);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [instance, setInstance] = useState<Instance>();
  const [notice, setNotice] = useState<Notice | null>(null);
  const [view, setView] = useState<"main" | "instances" | "hands">("main");

  const reload = useCallback(async () => {
    setInstances(await store.list());
    setInstance(await store.active());
  }, []);
  useEffect(() => {
    void reload().finally(() => setReady(true));
  }, [reload]);

  const session = useMemo(
    () =>
      instance &&
      new Session(instance, store, fetch.bind(globalThis), () =>
        setNotice({ kind: "signedOut", host: new URL(instance.url).host }),
      ),
    [instance],
  );
  const api = useMemo(
    () =>
      session ? createBragnanClient({ baseUrl: session.instance.url, fetch: session.fetch }) : undefined,
    [session],
  );
  const [locale, setLocale] = useState<string | null>(null);
  const [offered, setOffered] = useState(false);
  const [connected, setConnected] = useState(false);
  const [tabAddress, setTabAddress] = useState<string>();
  useEffect(() => {
    void hands().then((h) => setConnected(h !== null));
    // The click on the button of the extension lets it see the address of this one tab.
    void target(params)
      .then((t) => t && browser.tabs.get(t.tabId))
      .then((tab) => setTabAddress(tab?.url))
      .catch(() => undefined);
  }, [view]);
  useEffect(() => {
    if (!api) return;
    void api.GET("/api/v1/me").then(
      (r) => {
        setLocale(r.data?.user.locale ?? null);
        setOffered(r.data?.features.includes("your_browser") ?? false);
      },
      () => undefined,
    );
  }, [api]);

  // Does the instance still prove it is the one paired, and at which address?
  useEffect(() => {
    if (!instance) return;
    const host = new URL(instance.url).host;
    void checkAddress(instance, fetch.bind(globalThis), allowHttp).then((r) => {
      if (r.kind === "moved") setNotice({ kind: "moved", host, url: r.url });
      if (r.kind === "untrusted") setNotice({ kind: "untrusted", host });
    });
  }, [instance]);

  if (!ready) return null;
  if (params.has("ask")) {
    return (
      <I18n locale={locale}>
        <Header />
        <AskHere />
      </I18n>
    );
  }
  const pairing = params.has("pair") || !instance;
  return (
    <I18n locale={locale}>
      <Header />
      {pairing ? (
        <Pair onPaired={reload} />
      ) : view === "instances" ? (
        <InstanceList
          instances={instances}
          active={instance}
          onChange={reload}
          onBack={() => setView("main")}
        />
      ) : view === "hands" && api ? (
        <HandsScreen
          instance={instance}
          api={api}
          offered={offered}
          tabAddress={tabAddress}
          onBack={() => setView("main")}
        />
      ) : (
        <>
          {notice && <NoticeBar notice={notice} instance={instance} onDone={() => void reload()} />}
          {session && api && (
            <Share
              instance={instance}
              api={api}
              blocked={notice?.kind === "untrusted" || notice?.kind === "signedOut"}
              onInstances={() => setView("instances")}
              // Where nobody turned it on, there is nothing to choose; who connected it can still disconnect it.
              onHands={offered || connected ? () => setView("hands") : undefined}
            />
          )}
        </>
      )}
    </I18n>
  );
}

function Header() {
  return (
    <header className="head">
      <img src="/icon/48.png" alt="" width={24} height={24} />
      <span>Bragnan</span>
    </header>
  );
}

function NoticeBar({ notice, instance, onDone }: { notice: Notice; instance: Instance; onDone: () => void }) {
  const t = useTranslations("settings");
  if (notice.kind === "moved") {
    return (
      <div className="notice" role="status">
        <p>{t("moved", { host: notice.host, url: notice.url })}</p>
        <button
          type="button"
          onClick={() => {
            // The browser asks right away, inside the click: then the new address is used.
            void browser.permissions.request({ origins: [originPattern(notice.url)] }).then(async (ok) => {
              if (!ok) return;
              await store.update(instance.id, { url: notice.url, name: new URL(notice.url).host });
              onDone();
            });
          }}
        >
          {t("useAddress")}
        </button>
      </div>
    );
  }
  return (
    <div className="notice danger" role="alert">
      <p>{t(notice.kind, { host: notice.host })}</p>
      {notice.kind === "signedOut" && (
        <button type="button" onClick={openPairing}>
          {t("add")}
        </button>
      )}
    </div>
  );
}
