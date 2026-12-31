"use client";

import { useFormatter, useTranslations } from "next-intl";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { DIGITS, lasting, type TerminalEnd } from "@bragnan/client/serverTerminal";
import { ApiError } from "@bragnan/sdk";
import { type ServerTerminal, useOpenServerTerminal } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { Explained } from "../Explain";
import { COLOURS, type Size, TerminalFrame } from "./TerminalFrame";

/** What the terminal is opened with: its own size is told as soon as it is on screen. */
const FIRST = { cols: 80, rows: 24 };

/**
 * The terminal before its shell: it asks for the code itself, on a line of its own, as `sudo` does (ADR-0284). While the code
 * before is still good, a press of Enter is enough: a shell that opened by itself would be told to everybody each time
 * somebody passes by.
 */
export function TerminalPrompt({
  about,
  ended,
  size,
  onOpen,
}: {
  about: ServerTerminal;
  ended: TerminalEnd | null;
  size: Size;
  onOpen: (id: string) => void;
}) {
  const t = useTranslations("serverTerminal");
  const tips = useTranslations("tips.serverTerminal");
  const tc = useTranslations();
  const format = useFormatter();
  const open = useOpenServerTerminal();
  const [code, setCode] = useState("");
  /** The code that was refused, as it stays written above the next one. */
  const [wrong, setWrong] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const enter = useRef<HTMLButtonElement>(null);
  const waits = about.wait > 0;
  const trusted = about.trusted > 0;
  // In a widget, a page that opens does not take the keyboard.
  const takes = !size.fill || size.full || ended !== null;

  useEffect(() => {
    if (takes) (field.current ?? enter.current)?.focus({ preventScroll: true });
  }, [takes, trusted, waits]);

  const time = (minutes: number) => {
    const { value, unit } = lasting(minutes);
    return format.number(value, { style: "unit", unit, unitDisplay: "long" });
  };
  const ask = (typed: string) => {
    if (open.isPending) return;
    setWrong(null);
    open.mutate(
      { code: typed || undefined, ...FIRST },
      {
        onSuccess: ({ id }) => onOpen(id),
        onError: (e) => {
          setCode("");
          // Without a code, the time of the one before ran out: the line that asks for it is there by now.
          if (typed && e instanceof ApiError && e.fields.some((f) => f.field === "code")) setWrong(typed);
          requestAnimationFrame(() => field.current?.focus({ preventScroll: true }));
        },
      },
    );
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (code.length === DIGITS) ask(code);
  };
  const said = () => {
    const e = open.error;
    if (!e || (e instanceof ApiError && e.fields.some((f) => f.field === "code"))) return null;
    if (e instanceof ApiError && e.status === 429) return t("waitLater");
    if (e instanceof ApiError && e.fields.some((f) => f.code === "too_many")) return t("tooMany");
    return errorMessage(e, tc);
  };
  const problem = waits ? t("wait", { minutes: Math.ceil(about.wait / 60) }) : said();

  return (
    <TerminalFrame size={size}>
      {(surface) => (
        // Pressed anywhere, a terminal takes the keyboard: the field and the button are there for everybody else.
        // eslint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-static-element-interactions
        <div
          className={`${surface} server-prompt`}
          style={{ background: COLOURS.background, color: COLOURS.foreground }}
          onClick={() => {
            if (!window.getSelection()?.toString()) (field.current ?? enter.current)?.focus();
          }}
        >
          <p data-kind="quiet">{t("rules")}</p>
          {ended && (
            <p data-kind={ended === "left" || ended === "closed" ? "ok" : "warn"} role="status">
              {t(`ended.${ended}`)}
            </p>
          )}
          {wrong && (
            <p>
              {t("code")}: {wrong}
            </p>
          )}
          {[wrong && t("wrong"), problem].map(
            (said) =>
              said && (
                <p key={said} data-kind="bad" role="alert">
                  {said}
                </p>
              ),
          )}
          {waits ? null : open.isPending ? (
            <p role="status">
              {t("opening")}
              <span className="server-cursor" aria-hidden="true" />
            </p>
          ) : trusted ? (
            <>
              <p data-kind="quiet">{t("trusted", { time: time(Math.ceil(about.trusted / 60)) })}</p>
              <Explained info={tips("open")} position="bottom-start">
                <button ref={enter} type="button" onClick={() => ask("")}>
                  {t("enter")}
                  <span className="server-cursor" aria-hidden="true" />
                </button>
              </Explained>
            </>
          ) : (
            <form onSubmit={submit}>
              <p id="server-terminal-code" data-kind="quiet">
                {t("codeAbout")}
                {about.code_minutes > 0 && ` ${t("goodFor", { time: time(about.code_minutes) })}`}
              </p>
              <label>
                {t("code")}:{" "}
                <span className="inline-flex items-center" dir="ltr">
                  <input
                    ref={field}
                    inputMode="numeric"
                    autoComplete="one-time-code"
                    aria-describedby="server-terminal-code"
                    enterKeyHint="go"
                    value={code}
                    // As wide as what is typed: the cursor follows it. Never nothing, or it could not be pressed.
                    style={{ width: `${code.length}ch`, minWidth: 1 }}
                    onChange={(e) => {
                      const typed = e.currentTarget.value.replace(/\D/g, "").slice(0, DIGITS);
                      setCode(typed);
                      // The last digit is enough, as on the page of the second step.
                      if (typed.length === DIGITS) ask(typed);
                    }}
                  />
                  <span className="server-cursor" aria-hidden="true" />
                </span>
              </label>
            </form>
          )}
        </div>
      )}
    </TerminalFrame>
  );
}
