/**
 * "Act in this browser" (ADR-0169): the only place where a person chooses the sites that Bragnan may read or use here,
 * and where it is paused, started again and disconnected. Everything is off at first.
 */
import { useCallback, useEffect, useState } from "react";
import { browser } from "wxt/browser";
import { inspect, type Instance } from "@bragnan/client";
import type { BragnanClient } from "@bragnan/sdk";
import { useLocale, useTranslations } from "use-intl";
import {
  begin,
  browserName,
  change,
  giveBack,
  hands,
  patterns,
  type Hands,
  type Message,
} from "../lib/hands";
import { siteOf, type Ask, type Site } from "../lib/orders";

const tell = (m: Message) => browser.runtime.sendMessage(m).catch(() => undefined);

/** What is chosen for a site, in one list: from the least to the most. */
type Level = "read" | "use";
const LEVELS: Level[] = ["read", "use"];
const ASKS: Ask[] = ["here", "app", "never"];

/** The state kept by the extension, read again each time it changes: the page's own Stop button changes it too. */
function useHands(): [Hands | null | undefined, () => Promise<void>] {
  const [state, setState] = useState<Hands | null>();
  const read = useCallback(async () => setState(await hands()), []);
  useEffect(() => {
    void read();
    const heard = () => void read();
    browser.storage.local.onChanged.addListener(heard);
    return () => browser.storage.local.onChanged.removeListener(heard);
  }, [read]);
  return [state, read];
}

export function HandsScreen({
  instance,
  api,
  offered,
  tabAddress,
  onBack,
}: {
  instance: Instance;
  api: BragnanClient;
  /** Whether the administrator turned it on. */
  offered: boolean;
  /** The page the person looks at, when the browser says it. */
  tabAddress?: string;
  onBack: () => void;
}) {
  const t = useTranslations("hands");
  const tc = useTranslations("common");
  const [state] = useHands();
  if (state === undefined) return null;
  const here = state && state.instance.id === instance.id ? state : null;
  return (
    <main className="body">
      <div className="row spread">
        <h1>{t("title")}</h1>
        <button type="button" className="link" onClick={onBack}>
          {tc("back")}
        </button>
      </div>
      {here ? (
        <Connected h={here} tabAddress={tabAddress} />
      ) : (
        <Begin instance={instance} api={api} offered={offered} other={state?.instance.name} />
      )}
    </main>
  );
}

function Begin({
  instance,
  api,
  offered,
  other,
}: {
  instance: Instance;
  api: BragnanClient;
  offered: boolean;
  other?: string;
}) {
  const t = useTranslations("hands");
  const tc = useTranslations("common");
  const words = useWords();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const start = async () => {
    setBusy(true);
    setFailed(false);
    try {
      // The key that signs the orders is the one this browser was paired with: read now, checked against it.
      const doc = await inspect(instance.url, fetch.bind(globalThis), instance.fingerprint);
      const { data } = await api.POST("/api/v1/computers", { body: { name: browserName() || "Browser" } });
      if (!data) throw new Error("refused");
      await begin(
        {
          instance,
          key: doc.public_key,
          computer: data.id,
          sites: [],
          paused: false,
          last: 0,
          words,
          journal: [],
        },
        { token: data.token, expiresAt: data.expires_at, refreshToken: data.refresh_token },
      );
      await tell({ bragnan: "changed" });
    } catch {
      setFailed(true);
    }
    setBusy(false);
  };
  return (
    <>
      <p>{t("intro")}</p>
      <ul className="points small muted">
        <li>{t("pointSites")}</li>
        <li>{t("pointAsks")}</li>
        <li>{t("pointPrivate")}</li>
        <li>{t("pointSeen")}</li>
      </ul>
      {!offered && (
        <p className="notice" role="status">
          {t("off")}
        </p>
      )}
      {other && (
        <p className="notice" role="status">
          {t("other", { name: other })}
        </p>
      )}
      <button
        type="button"
        className="primary"
        disabled={busy || !offered || !!other}
        onClick={() => void start()}
      >
        {t("start")}
      </button>
      {failed && (
        <p className="error" role="alert">
          {tc("error")}
        </p>
      )}
    </>
  );
}

/** The mark on the pages is shown by the background, which has no catalog: it gets its texts from here. */
function useWords() {
  const t = useTranslations("hands");
  const locale = useLocale();
  return { using: t("using"), stop: t("stop"), rtl: locale === "ar" };
}

function Connected({ h, tabAddress }: { h: Hands; tabAddress?: string }) {
  const t = useTranslations("hands");
  const words = useWords();
  const { using, stop, rtl } = words;
  // The language may have changed since.
  useEffect(() => {
    void change((x) => ({ ...x, words: { using, stop, rtl } }));
  }, [using, stop, rtl]);
  const pause = (paused: boolean) =>
    void change((x) => ({ ...x, paused })).then(() => tell({ bragnan: "changed" }));
  return (
    <>
      <div className={h.paused ? "notice" : "notice good"} role="status">
        <p>{h.paused ? t("paused") : h.sites.length ? t("ready") : t("noSite")}</p>
        <div className="row">
          <button type="button" className={h.paused ? "primary" : ""} onClick={() => pause(!h.paused)}>
            {t(h.paused ? "resume" : "pause")}
          </button>
          <button type="button" className="danger" onClick={() => void tell({ bragnan: "disconnect" })}>
            {t("disconnect")}
          </button>
        </div>
      </div>
      <Add h={h} tabAddress={tabAddress} />
      {h.sites.length > 0 && (
        <section aria-labelledby="sites">
          <h2 id="sites">{t("sites")}</h2>
          <ul className="list">
            {h.sites.map((s) => (
              <SiteRow key={s.name} site={s} instance={new URL(h.instance.url).hostname} />
            ))}
          </ul>
        </section>
      )}
      <Journal h={h} />
    </>
  );
}

/** Changes a site from what is kept, not from what is on screen: a second choice made at once keeps the first. */
async function put(name: string, chosen: Partial<Omit<Site, "name">>): Promise<void> {
  await change((x) => {
    // The least first: the person widens it.
    const before: Site = x.sites.find((s) => s.name === name) ?? { name, write: false, ask: "here" };
    const others = x.sites.filter((s) => s.name !== name);
    return {
      ...x,
      sites: [...others, { ...before, ...chosen }].sort((a, b) => a.name.localeCompare(b.name)),
    };
  });
  await tell({ bragnan: "changed" });
}

function Add({ h, tabAddress }: { h: Hands; tabAddress?: string }) {
  const t = useTranslations("hands");
  const now = tabAddress ? siteOf(tabAddress) : null;
  const suggested = now && !h.sites.some((s) => s.name === now) ? now : "";
  const [typed, setTyped] = useState(suggested);
  const [error, setError] = useState<"notASite" | "denied">();
  const add = () => {
    const text = typed.trim().toLowerCase();
    const name = siteOf(text.includes("://") ? text : `https://${text}`);
    if (!name) {
      setError("notASite");
      return;
    }
    setError(undefined);
    // Asked inside the click: browsers only allow it there.
    void browser.permissions.request({ origins: patterns(name) }).then(async (granted) => {
      if (!granted) {
        setError("denied");
        return;
      }
      await put(name, {});
      setTyped("");
    });
  };
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        add();
      }}
    >
      <label>
        {t("add")}
        <input
          value={typed}
          onChange={(e) => setTyped(e.target.value)}
          placeholder="example.com"
          inputMode="url"
          autoComplete="off"
          spellCheck={false}
          required
        />
      </label>
      <p className="muted small">{t("addHelp")}</p>
      <div className="row">
        <button type="submit" className="primary">
          {t("allow")}
        </button>
      </div>
      {error && (
        <p className="error" role="alert">
          {t(error)}
        </p>
      )}
    </form>
  );
}

function SiteRow({ site, instance }: { site: Site; instance: string }) {
  const t = useTranslations("hands");
  const remove = async () => {
    await change((x) => ({ ...x, sites: x.sites.filter((s) => s.name !== site.name) }));
    await giveBack(site.name, instance);
    await tell({ bragnan: "changed" });
  };
  const level: Level = site.write ? "use" : "read";
  return (
    <li>
      <div className="row spread site">
        <strong>
          <bdi>{site.name}</bdi>
        </strong>
        <button
          type="button"
          className="danger"
          aria-label={t("removeSite", { site: site.name })}
          onClick={() => void remove()}
        >
          {t("remove")}
        </button>
      </div>
      <label>
        {t("may")}
        <select value={level} onChange={(e) => void put(site.name, { write: e.target.value === "use" })}>
          {LEVELS.map((l) => (
            <option key={l} value={l}>
              {t(`level.${l}`)}
            </option>
          ))}
        </select>
      </label>
      <label>
        {t("asks")}
        <select value={site.ask} onChange={(e) => void put(site.name, { ask: e.target.value as Ask })}>
          {ASKS.map((a) => (
            <option key={a} value={a}>
              {t(`ask.${a}`)}
            </option>
          ))}
        </select>
      </label>
      {site.write && site.ask === "never" && <p className="muted small">{t("alwaysAsks")}</p>}
    </li>
  );
}

function Journal({ h }: { h: Hands }) {
  const t = useTranslations("hands");
  const locale = useLocale();
  if (h.journal.length === 0) return null;
  const when = new Intl.DateTimeFormat(locale, { dateStyle: "short", timeStyle: "short" });
  return (
    <details>
      <summary>{t("journal")}</summary>
      <ul className="list journal">
        {h.journal.slice(0, 50).map((l) => (
          <li key={`${l.at}:${l.about}`}>
            <div>
              <span>{t(`did.${l.kind}`)}</span>
              <span className="small">
                <bdi>{l.about}</bdi>
              </span>
              <span className="muted small">
                {when.format(l.at)} · {t(l.how === "done" ? "howDone" : "howNot")}
              </span>
            </div>
          </li>
        ))}
      </ul>
    </details>
  );
}
