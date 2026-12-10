/**
 * Pairing: the address and one-time code from the instance (or a pasted `bragnan://pair` link).
 * The browser grants access to that one origin, the signed discovery document is checked, the
 * person compares the key, and only then is the code sent.
 */
import { useState } from "react";
import { browser } from "wxt/browser";
import type { Discovery } from "@bragnan/sdk";
import { inspect, normalizeUrl, PairingFailure, readLink, redeem } from "@bragnan/client";
import { useTranslations } from "use-intl";
import { originPattern } from "../lib/clip";
import { allowHttp, store } from "./shared";

function browserName(): string {
  const ua = navigator.userAgent;
  if (ua.includes("Firefox/")) return "Firefox";
  if (ua.includes("Edg/")) return "Edge";
  return "Chrome";
}

type Step =
  { kind: "form" } | { kind: "confirm"; url: string; code: string; doc: Discovery } | { kind: "done" };

export function Pair({ onPaired }: { onPaired: () => Promise<void> }) {
  const t = useTranslations("pair");
  const tc = useTranslations("common");
  const [address, setAddress] = useState("");
  const [code, setCode] = useState("");
  const [name, setName] = useState(browserName());
  const [step, setStep] = useState<Step>({ kind: "form" });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();

  const fail = (e: unknown) => {
    setBusy(false);
    setError(e instanceof PairingFailure ? t(`errors.${e.reason}`) : tc("error"));
  };

  const check = () => {
    setError(undefined);
    const link = readLink(address);
    let url: string;
    try {
      url = normalizeUrl(link?.url ?? address, allowHttp);
    } catch (e) {
      fail(e);
      return;
    }
    const oneTime = (link?.code ?? code).trim();
    if (!oneTime) {
      fail(new PairingFailure("invalid_link"));
      return;
    }
    setBusy(true);
    // Asked inside the click, before anything else: browsers only allow it there.
    void browser.permissions
      .request({ origins: [originPattern(url)] })
      .then(async (granted) => {
        if (!granted) {
          setBusy(false);
          setError(t("denied"));
          return;
        }
        const doc = await inspect(url, fetch.bind(globalThis), link?.fingerprint);
        setBusy(false);
        setStep({ kind: "confirm", url, code: oneTime, doc });
      })
      .catch(fail);
  };

  const confirm = (s: Extract<Step, { kind: "confirm" }>) => {
    setBusy(true);
    setError(undefined);
    void redeem(s.url, s.code, s.doc, name.trim() || browserName(), fetch.bind(globalThis))
      .then(async (p) => {
        await store.add(p.instance, p.tokens);
        setBusy(false);
        setStep({ kind: "done" });
        await onPaired();
      })
      .catch(fail);
  };

  if (step.kind === "done") {
    return (
      <main className="body">
        <h1>{t("title")}</h1>
        <p className="ok" role="status">
          {t("paired")}
        </p>
        <button type="button" onClick={() => window.close()}>
          {tc("close")}
        </button>
      </main>
    );
  }

  return (
    <main className="body">
      <h1>{t("title")}</h1>
      {step.kind === "form" ? (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            check();
          }}
        >
          <p className="muted">{t("intro")}</p>
          <label>
            {t("url")}
            <input
              value={address}
              onChange={(e) => setAddress(e.target.value)}
              placeholder="https://"
              autoComplete="url"
              inputMode="url"
              required
            />
          </label>
          {!address.trim().startsWith("bragnan://") && (
            <label>
              {t("code")}
              <input
                value={code}
                onChange={(e) => setCode(e.target.value)}
                placeholder="bgp_…"
                autoComplete="off"
              />
            </label>
          )}
          <label>
            {t("deviceName")}
            <input value={name} onChange={(e) => setName(e.target.value)} maxLength={120} />
          </label>
          <p className="muted small">{t("permission")}</p>
          <button type="submit" className="primary" disabled={busy}>
            {busy ? "…" : t("check")}
          </button>
        </form>
      ) : (
        <section aria-labelledby="fp-title">
          <h2 id="fp-title">{t("fingerprintTitle")}</h2>
          <p className="fingerprint" data-testid="fingerprint">
            {step.doc.fingerprint}
          </p>
          <p className="muted">{t("fingerprintBody")}</p>
          <div className="row">
            <button type="button" className="primary" disabled={busy} onClick={() => confirm(step)}>
              {busy ? t("pairing") : t("confirm")}
            </button>
            <button type="button" onClick={() => setStep({ kind: "form" })} disabled={busy}>
              {tc("cancel")}
            </button>
          </div>
        </section>
      )}
      {error && (
        <p className="error" role="alert">
          {error}
        </p>
      )}
    </main>
  );
}
