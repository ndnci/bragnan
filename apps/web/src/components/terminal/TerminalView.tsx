"use client";

import "@xterm/xterm/css/xterm.css";
import { ActionIcon, Button, Tooltip } from "@mantine/core";
import {
  IconArrowDown,
  IconArrowLeft,
  IconArrowRight,
  IconArrowsMaximize,
  IconArrowsMinimize,
  IconArrowUp,
  IconPower,
  IconTerminal2,
} from "@tabler/icons-react";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import {
  bytesOf,
  endOf,
  keyOf,
  type TerminalEnd,
  type TerminalKey,
  Typing,
  withCtrl,
} from "@bragnan/client/serverTerminal";
import { ApiError } from "@bragnan/sdk";
import { closeServerTerminal, resizeServerTerminal, typeInServerTerminal } from "@/lib/api";
import { LiveSource } from "@/lib/liveSource";
import { usePhone } from "@/lib/screen";
import { isAndroid, softKeyboard } from "@/lib/softKeyboard";
import { useSure } from "@/lib/useSure";
import { Explained } from "../Explain";
import { useHoldsEscape } from "../FormModal";
import { Notice } from "../Notice";

/** The same in light and dark, as programs choose their colours for a dark screen. */
const COLOURS = {
  background: "#10141b",
  foreground: "#e6e9ef",
  cursor: "#e6e9ef",
  cursorAccent: "#10141b",
  selectionBackground: "#3b4a66",
};

const ARROWS = { up: IconArrowUp, down: IconArrowDown, left: IconArrowLeft, right: IconArrowRight };

/**
 * A terminal of the server that is open (ADR-0263): what it shows, and what is typed in it. Shown again within a minute,
 * it comes back with what was on screen.
 */
export function TerminalView({
  id,
  back,
  fill,
  onEnd,
}: {
  id: string;
  /** It was open before this screen: what it showed is written again first. */
  back: boolean;
  /** It takes the height there is. */
  fill?: boolean;
  onEnd: (why: TerminalEnd) => void;
}) {
  const t = useTranslations("serverTerminal");
  const tips = useTranslations("tips.serverTerminal");
  const sure = useSure();
  const phone = usePhone();
  const box = useRef<HTMLElement>(null);
  const surface = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const [full, setFull] = useState(false);
  const [focused, setFocused] = useState(false);
  const [lost, setLost] = useState(false);
  const [ctrl, setCtrl] = useState(false);
  const held = useRef(false);
  // Escape is for the program that runs in it, not for the window around.
  useHoldsEscape(focused);

  const ended = useRef(onEnd);
  const label = useRef("");
  useEffect(() => {
    ended.current = onEnd;
    label.current = t("screen");
    held.current = ctrl;
  });

  useEffect(() => {
    if (!surface.current) return;
    const screen = new Terminal({
      fontSize: 13,
      fontFamily: "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace",
      cursorBlink: true,
      scrollback: 5_000,
      screenReaderMode: true,
      theme: COLOURS,
      // Dark blue and dark red are read on a dark screen too.
      minimumContrastRatio: 4.5,
      // A program could write a link that says one address and leads to another.
      linkHandler: { activate: () => {} },
    });
    const fit = new FitAddon();
    screen.loadAddon(fit);
    screen.open(surface.current);
    screen.textarea?.setAttribute("aria-label", label.current);
    term.current = screen;
    const keyboard =
      screen.textarea && isAndroid(navigator.userAgent)
        ? softKeyboard(screen.textarea, (text) => screen.input(text))
        : undefined;

    // Closed while the connection was lost: nothing on the stream says so.
    const over = (e: unknown) => {
      if (e instanceof ApiError && (e.status === 404 || e.status === 403)) {
        source.close();
        ended.current("closed");
        return true;
      }
      return false;
    };
    const tellSize = () =>
      void resizeServerTerminal(id, { cols: screen.cols, rows: screen.rows }).catch(over);
    const source = new LiveSource(`/api/v1/admin/terminal/${id}/shown`, true, tellSize);
    const typing = new Typing(
      (text) => typeInServerTerminal(id, text),
      (e) => over(e) || setLost(true),
    );
    // What it showed before holds questions of programs, which this screen would answer a second time.
    let quiet = back;
    screen.onData((text) => {
      if (quiet) return;
      setLost(false);
      typing.type(held.current ? withCtrl(text) : text);
      setCtrl(false);
    });

    let told: ReturnType<typeof setTimeout> | undefined;
    screen.onResize(() => {
      clearTimeout(told);
      told = setTimeout(tellSize, 200);
    });
    const watch = new ResizeObserver(() => fit.fit());
    watch.observe(surface.current);
    fit.fit();
    tellSize();
    // On a page with other widgets, one that was open already does not take the keyboard.
    if (!(fill && back)) screen.focus();

    source.addEventListener("text", (e) =>
      screen.write(bytesOf((e as MessageEvent<string>).data), () => {
        quiet = false;
      }),
    );
    source.addEventListener("end", (e) => {
      source.close();
      ended.current(endOf((e as MessageEvent<string>).data));
    });
    return () => {
      source.close();
      typing.stop();
      watch.disconnect();
      clearTimeout(told);
      keyboard?.();
      screen.dispose();
      term.current = null;
    };
  }, [id, back, fill]);

  const enlarge = (on: boolean) => {
    const el = box.current;
    if (!el?.showPopover) return;
    if (on) {
      el.setAttribute("popover", "manual");
      el.showPopover();
    } else {
      el.hidePopover();
      el.removeAttribute("popover");
    }
    setFull(on);
    term.current?.focus();
  };
  const press = (key: TerminalKey) => {
    const screen = term.current;
    screen?.input(keyOf(key, screen.modes.applicationCursorKeysMode));
    screen?.focus();
  };
  const close = () =>
    void sure("serverTerminal", {}, () => {
      if (full) enlarge(false);
      void closeServerTerminal(id).catch(() => {});
      onEnd("closed");
    });

  return (
    <figure
      ref={box}
      data-testid="server-terminal"
      className={
        full
          ? "fixed inset-0 m-0 flex h-dvh max-h-none w-dvw max-w-none flex-col gap-2 border-0 bg-bg p-3 text-ink"
          : `m-0 flex flex-col gap-2 ${fill ? "h-full min-h-[220px]" : ""}`
      }
    >
      <figcaption className="flex items-center justify-end gap-2 text-sm">
        {/* A widget says its name above. */}
        {(!fill || full) && <IconTerminal2 size={16} className="shrink-0 text-muted" aria-hidden="true" />}
        <span className={`min-w-0 flex-1 font-medium ${fill && !full ? "sr-only" : ""}`}>{t("screen")}</span>
        <Tooltip label={t(full ? "smaller" : "larger")}>
          <ActionIcon
            variant="subtle"
            aria-label={t(full ? "smaller" : "larger")}
            onClick={() => enlarge(!full)}
          >
            {full ? (
              <IconArrowsMinimize size={16} aria-hidden="true" />
            ) : (
              <IconArrowsMaximize size={16} aria-hidden="true" />
            )}
          </ActionIcon>
        </Tooltip>
        <Explained info={tips("close")}>
          <Button
            size="xs"
            variant="default"
            leftSection={<IconPower size={14} aria-hidden="true" />}
            onClick={close}
          >
            {t("close")}
          </Button>
        </Explained>
      </figcaption>
      <div
        ref={surface}
        dir="ltr"
        onFocus={() => setFocused(true)}
        onBlur={() => setFocused(false)}
        className={`overflow-hidden rounded-xl border border-line p-2 ${full || fill ? "min-h-0 flex-1" : "h-[clamp(240px,calc(100dvh-420px),520px)]"}`}
        style={{ background: COLOURS.background }}
      />
      {phone && (
        <div role="group" aria-label={t("keys.label")} dir="ltr" className="flex flex-wrap gap-1.5">
          <Explained info={tips("ctrl")}>
            <Button
              size="xs"
              variant={ctrl ? "filled" : "default"}
              aria-pressed={ctrl}
              onClick={() => {
                setCtrl(!ctrl);
                term.current?.focus();
              }}
            >
              {t("keys.ctrl")}
            </Button>
          </Explained>
          {(["esc", "tab"] as const).map((key) => (
            <Button key={key} size="xs" variant="default" onClick={() => press(key)}>
              {t(`keys.${key}`)}
            </Button>
          ))}
          {(["left", "up", "down", "right"] as const).map((key) => {
            const Arrow = ARROWS[key];
            return (
              <Tooltip key={key} label={t(`keys.${key}`)}>
                <ActionIcon
                  size={30}
                  variant="default"
                  aria-label={t(`keys.${key}`)}
                  onClick={() => press(key)}
                >
                  <Arrow size={16} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            );
          })}
        </div>
      )}
      {lost && <Notice role="alert">{t("notSent")}</Notice>}
    </figure>
  );
}
