"use client";

import "@xterm/xterm/css/xterm.css";
import { ActionIcon, Button, Tooltip } from "@mantine/core";
import {
  IconArrowDown,
  IconArrowLeft,
  IconArrowRight,
  IconArrowUp,
  IconFileUpload,
  IconPower,
} from "@tabler/icons-react";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { useTranslations } from "next-intl";
import { type DragEvent, useEffect, useRef, useState } from "react";
import {
  bytesOf,
  endOf,
  keyOf,
  type TerminalEnd,
  type TerminalKey,
  typedPath,
  Typing,
  withCtrl,
} from "@bragnan/client/serverTerminal";
import { ApiError } from "@bragnan/sdk";
import { closeServerTerminal, resizeServerTerminal, typeInServerTerminal } from "@/lib/api";
import { LiveSource } from "@/lib/liveSource";
import { usePhone } from "@/lib/screen";
import { isAndroid, softKeyboard } from "@/lib/softKeyboard";
import { useSure } from "@/lib/useSure";
import { GiveFile } from "../files/ChooseFile";
import { Explained } from "../Explain";
import { useHoldsEscape } from "../FormModal";
import { Notice } from "../Notice";
import { SentFiles, useSentFiles } from "./SentFiles";
import { COLOURS, type Size, TerminalFrame } from "./TerminalFrame";

const ARROWS = { up: IconArrowUp, down: IconArrowDown, left: IconArrowLeft, right: IconArrowRight };

/**
 * A terminal of the server that is open (ADR-0263): what it shows, and what is typed in it. Shown again within a minute,
 * it comes back with what was on screen.
 */
export function TerminalView({
  id,
  back,
  size,
  onEnd,
}: {
  id: string;
  /** It was open before this screen: what it showed is written again first. */
  back: boolean;
  size: Size;
  onEnd: (why: TerminalEnd) => void;
}) {
  const t = useTranslations("serverTerminal");
  const tips = useTranslations("tips.serverTerminal");
  const sure = useSure();
  const phone = usePhone();
  const { fill, full, onFull } = size;
  const surface = useRef<HTMLDivElement>(null);
  const term = useRef<Terminal | null>(null);
  const [focused, setFocused] = useState(false);
  const [lost, setLost] = useState(false);
  const [ctrl, setCtrl] = useState(false);
  const [dropping, setDropping] = useState(false);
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

    // Pasted, as everywhere else, and not the control character that nearly nobody types: Ctrl+C and the others go to the program.
    screen.attachCustomKeyEventHandler(
      (e) => !(e.ctrlKey && !e.shiftKey && !e.altKey && !e.metaKey && e.key.toLowerCase() === "v"),
    );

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
    onFull(on);
    term.current?.focus();
  };
  const files = useSentFiles(id, (path) => {
    const typed = typedPath(path);
    if (typed) term.current?.paste(typed);
    term.current?.focus();
  });
  const over = (e: DragEvent) => {
    if (!e.dataTransfer.types.includes("Files")) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "copy";
    setDropping(true);
  };
  const press = (key: TerminalKey) => {
    const screen = term.current;
    screen?.input(keyOf(key, screen.modes.applicationCursorKeysMode));
    screen?.focus();
  };
  const close = () =>
    void sure("serverTerminal", {}, () => {
      void closeServerTerminal(id).catch(() => {});
      onEnd("closed");
    });

  const keys = (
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
            <ActionIcon size={30} variant="default" aria-label={t(`keys.${key}`)} onClick={() => press(key)}>
              <Arrow size={16} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        );
      })}
    </div>
  );

  return (
    <TerminalFrame
      size={{ ...size, onFull: enlarge }}
      actions={
        <>
          <GiveFile multiple onChange={(picked) => files.send(picked)}>
            {(props) => (
              <Explained info={tips("send")}>
                <Button
                  size="xs"
                  variant="default"
                  leftSection={<IconFileUpload size={14} aria-hidden="true" />}
                  {...props}
                >
                  {t("files.send")}
                </Button>
              </Explained>
            )}
          </GiveFile>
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
        </>
      }
      below={
        <>
          {phone && keys}
          <SentFiles files={files} />
          {lost && <Notice role="alert">{t("notSent")}</Notice>}
        </>
      }
    >
      {(className) => (
        <div
          className={className}
          style={{ background: COLOURS.background }}
          onDragEnter={over}
          onDragOver={over}
          onDragLeave={(e) => {
            if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropping(false);
          }}
          onDrop={(e) => {
            setDropping(false);
            // Never left to the browser, which would open the file in place of the app.
            e.preventDefault();
            if (e.dataTransfer.files.length) files.send(Array.from(e.dataTransfer.files));
          }}
          onPasteCapture={(e) => {
            // Copied from a document, a text comes with its picture: the text is what a terminal wants.
            if (!e.clipboardData.files.length || e.clipboardData.getData("text/plain")) return;
            e.preventDefault();
            e.stopPropagation();
            files.send(Array.from(e.clipboardData.files), true);
          }}
        >
          <div
            ref={surface}
            dir="ltr"
            onFocus={() => setFocused(true)}
            onBlur={() => setFocused(false)}
            className="h-full"
          />
          {dropping && (
            <div className="server-drop" aria-hidden="true">
              <IconFileUpload size={28} />
              {t("files.drop")}
            </div>
          )}
        </div>
      )}
    </TerminalFrame>
  );
}
