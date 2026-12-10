/** Paired instances: choose the one to share with, pair another, or forget one in this browser. */
import { browser } from "wxt/browser";
import { Session, type Instance } from "@bragnan/client";
import { useTranslations } from "use-intl";
import { originPattern } from "../lib/clip";
import { openPairing, store } from "./shared";

async function forget(i: Instance) {
  // Ends this browser's session on the instance, then forgets it here whatever the answer.
  const s = new Session(i, store, fetch.bind(globalThis), () => undefined);
  await s.fetch(`${i.url}/api/v1/auth/logout`, { method: "POST" }).catch(() => undefined);
  await store.remove(i.id);
  await browser.permissions.remove({ origins: [originPattern(i.url)] }).catch(() => false);
}

export function InstanceList({
  instances,
  active,
  onChange,
  onBack,
}: {
  instances: Instance[];
  active?: Instance;
  onChange: () => Promise<void>;
  onBack: () => void;
}) {
  const t = useTranslations("settings");
  const tc = useTranslations("common");
  return (
    <main className="body">
      <div className="row spread">
        <h1>{t("title")}</h1>
        <button type="button" className="link" onClick={onBack}>
          {tc("close")}
        </button>
      </div>
      <ul className="list">
        {instances.map((i) => (
          <li key={i.id}>
            <div>
              <strong>{i.name}</strong>
              <span className="muted small">{i.url}</span>
            </div>
            <div className="row">
              {i.id === active?.id ? (
                <span className="ok small">{t("inUse")}</span>
              ) : (
                <button type="button" onClick={() => void store.setActive(i.id).then(onChange).then(onBack)}>
                  {t("use")}
                </button>
              )}
              <button type="button" className="danger" onClick={() => void forget(i).then(onChange)}>
                {t("forget")}
              </button>
            </div>
          </li>
        ))}
      </ul>
      <button type="button" onClick={openPairing}>
        {t("add")}
      </button>
    </main>
  );
}
