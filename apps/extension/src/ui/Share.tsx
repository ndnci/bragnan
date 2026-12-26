/**
 * Sharing the page: the person sees what was read, chooses what to send and where, and nothing
 * leaves the browser before they press a button. A screenshot is only taken when they ask for it,
 * and shown before it is sent.
 */
import { useEffect, useState } from "react";
import { browser } from "wxt/browser";
import type { BragnanClient } from "@bragnan/sdk";
import { refusedByRole, type Instance } from "@bragnan/client";
import { useTranslations } from "use-intl";
import { clipBody, defaultChoices, shareable, type Choices, type PageCapture } from "../lib/clip";
import { readPage, screenshot, target, type Target } from "../lib/page";

type Status =
  | { kind: "idle" }
  | { kind: "sending" }
  | { kind: "sent"; asked: boolean }
  | { kind: "error"; role?: boolean };

export function Share({
  instance,
  api,
  blocked,
  onInstances,
  onHands,
}: {
  instance: Instance;
  api: BragnanClient;
  blocked: boolean;
  onInstances: () => void;
  /** Opens what Bragnan may do in this browser; absent when nobody can use it. */
  onHands?: () => void;
}) {
  const t = useTranslations("share");
  const tc = useTranslations("common");
  const ts = useTranslations("settings");
  const th = useTranslations("hands");
  const [where, setWhere] = useState<Target | null>();
  const [page, setPage] = useState<PageCapture>();
  const [choices, setChoices] = useState<Choices>({ selection: false, text: false, screenshot: false });
  const [shot, setShot] = useState<string>();
  const [workspaces, setWorkspaces] = useState<{ id: string; name: string }[]>([]);
  const [workspace, setWorkspace] = useState<string>();
  const [note, setNote] = useState("");
  const [status, setStatus] = useState<Status>({ kind: "idle" });

  useEffect(() => {
    void target(new URLSearchParams(location.search)).then(async (tg) => {
      setWhere(tg);
      if (!tg) return;
      const p = await readPage(tg);
      setPage(p);
      setChoices(defaultChoices(p));
    });
    void api.GET("/api/v1/me").then(({ data }) => {
      const writable = (data?.workspaces ?? []).filter((w) => w.role !== "viewer");
      setWorkspaces(writable.map((w) => ({ id: w.id, name: w.name })));
      setWorkspace(writable.find((w) => w.kind === "personal")?.id ?? writable[0]?.id);
    });
  }, [api]);

  const toggleShot = (on: boolean) => {
    setChoices((c) => ({ ...c, screenshot: on }));
    if (on && where && !shot) {
      void screenshot(where).then(setShot, () => setChoices((c) => ({ ...c, screenshot: false })));
    }
  };

  const send = (ask: boolean) => {
    if (!page) return;
    setStatus({ kind: "sending" });
    const body = clipBody(page, choices, { screenshot: shot, note, workspaceId: workspace, ask });
    void api.POST("/api/v1/clips", { body }).then(
      ({ response, error }) =>
        setStatus(
          response.ok
            ? { kind: "sent", asked: ask }
            : { kind: "error", role: !!refusedByRole({ status: response.status, fields: error?.fields }) },
        ),
      () => setStatus({ kind: "error" }),
    );
  };

  const host = new URL(instance.url).host;
  if (status.kind === "sent") {
    return (
      <main className="body">
        <p className="ok" role="status">
          {status.asked ? t("sent") : t("kept")}
        </p>
        <div className="row">
          <button
            type="button"
            className="primary"
            onClick={() => void browser.tabs.create({ url: instance.url })}
          >
            {t("open")}
          </button>
          <button type="button" onClick={() => window.close()}>
            {tc("close")}
          </button>
        </div>
      </main>
    );
  }

  const ok = page ? shareable(page.url) : false;
  const sending = status.kind === "sending";
  return (
    <main className="body">
      <div className="row spread">
        <h1>{t("title")}</h1>
        <button type="button" className="link" onClick={onInstances} title={ts("title")}>
          {t("to", { name: instance.name || host })}
        </button>
      </div>
      {where === null && <p className="error">{t("unsupported")}</p>}
      {page && (
        <>
          <p className="page" title={page.url}>
            <strong>{page.title || page.url}</strong>
            <span className="muted small">{page.url}</span>
          </p>
          {!ok && <p className="error">{t("unsupported")}</p>}
          {ok && !page.readable && <p className="muted small">{t("restricted")}</p>}
          <fieldset disabled={!ok || sending}>
            <legend>{t("what")}</legend>
            <label className="check">
              <input type="checkbox" checked disabled />
              {t("address")}
            </label>
            <label className="check">
              <input
                type="checkbox"
                checked={choices.selection}
                disabled={!page.selection.trim()}
                onChange={(e) => setChoices((c) => ({ ...c, selection: e.target.checked }))}
              />
              {t("selection")}
              <span className="muted small">
                {page.selection.trim()
                  ? t("chars", { count: page.selection.trim().length })
                  : t("noSelection")}
              </span>
            </label>
            {choices.selection && <blockquote>{page.selection.trim().slice(0, 400)}</blockquote>}
            <label className="check">
              <input
                type="checkbox"
                checked={choices.text}
                disabled={!page.readable || !page.text.trim()}
                onChange={(e) => setChoices((c) => ({ ...c, text: e.target.checked }))}
              />
              {t("text")}
              {page.readable && (
                <span className="muted small">{t("chars", { count: page.text.trim().length })}</span>
              )}
            </label>
            <label className="check">
              <input
                type="checkbox"
                checked={choices.screenshot}
                disabled={!!where?.link}
                onChange={(e) => toggleShot(e.target.checked)}
              />
              {t("screenshot")}
            </label>
            {choices.screenshot && shot && <img className="shot" src={shot} alt={t("screenshot")} />}
          </fieldset>
          {workspaces.length > 1 && (
            <label>
              {t("workspace")}
              <select value={workspace} onChange={(e) => setWorkspace(e.target.value)} disabled={sending}>
                {workspaces.map((w) => (
                  <option key={w.id} value={w.id}>
                    {w.name}
                  </option>
                ))}
              </select>
            </label>
          )}
          <label>
            {t("note")}
            <textarea
              value={note}
              onChange={(e) => setNote(e.target.value)}
              placeholder={t("notePlaceholder")}
              rows={3}
              maxLength={4000}
              disabled={sending}
            />
          </label>
          <div className="row">
            <button
              type="button"
              className="primary"
              disabled={!ok || blocked || sending}
              onClick={() => send(true)}
            >
              {sending ? t("sending") : t("ask")}
            </button>
            <button type="button" disabled={!ok || blocked || sending} onClick={() => send(false)}>
              {t("keep")}
            </button>
          </div>
          {status.kind === "error" && (
            <p className="error" role="alert">
              {tc(status.role ? "role" : "error")}
            </p>
          )}
          <p className="muted small">{t("privacy")}</p>
        </>
      )}
      {onHands && (
        <button type="button" className="link start" onClick={onHands}>
          {th("title")}
        </button>
      )}
    </main>
  );
}
