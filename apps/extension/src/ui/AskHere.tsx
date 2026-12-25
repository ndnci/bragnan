/**
 * The question of a site that asks in this browser (ADR-0169): everything the person needs to decide, and nothing that
 * looks like something else. Closing the window is a no.
 */
import { useEffect, useState } from "react";
import { browser } from "wxt/browser";
import { useTranslations } from "use-intl";
import { question, type Message, type Question } from "../lib/hands";
import { HOLDS, kind } from "../lib/orders";

/** A character that shows nothing, or turns the text around it, is replaced by a mark. */
const seen = (text: string) => text.replace(/[\p{Cc}\p{Cf}]/gu, (c) => (c === "\n" ? c : "\ufffd"));

export function AskHere() {
  const t = useTranslations("hands");
  const [asked, setAsked] = useState<Question | null>();
  useEffect(() => {
    void question().then(setAsked);
  }, []);
  if (asked === undefined) return null;
  if (asked === null) {
    return (
      <main className="body">
        <p>{t("nothingAsked")}</p>
      </main>
    );
  }
  const answer = (yes: boolean) => {
    const m: Message = { bragnan: "answer", id: asked.id, yes };
    void browser.runtime.sendMessage(m).catch(() => undefined);
  };
  const { what } = asked;
  const act = what.do === "use" ? what.act : null;
  const written = act?.act === "fill" ? act.text : act?.act === "choose" ? act.choice : "";
  return (
    <main className="body">
      <h1>{t("question")}</h1>
      <p className="page">
        <strong>
          <bdi>{asked.site}</bdi>
        </strong>
        <span>{t(act ? "wantsUse" : "wantsRead")}</span>
      </p>
      <div className="notice">
        <p className="muted small">{t("first")}</p>
        <p className="what">
          {t(`did.${kind(what)}`)}
          {act && "name" in act && act.name && (
            <>
              {" "}
              <bdi>“{seen(act.name)}”</bdi>
            </>
          )}
          {what.do === "open" && <bdi className="small address">{seen(what.address)}</bdi>}
        </p>
        {written && <blockquote>{seen(written)}</blockquote>}
      </div>
      <p className="muted small">{t(act ? "holdsUse" : "holdsRead", { minutes: HOLDS / 60_000 })}</p>
      <div className="row">
        <button type="button" className="primary" onClick={() => answer(true)}>
          {t("yes")}
        </button>
        <button type="button" onClick={() => answer(false)}>
          {t("no")}
        </button>
      </div>
    </main>
  );
}
