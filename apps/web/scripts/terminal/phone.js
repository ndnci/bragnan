/**
 * The page that the phone app opens to draw a terminal of the server (ADR-0263). It asks the server nothing: the app gives
 * it what to show, and it says what was typed and its size. The same screen as the web's (TerminalView.tsx).
 */
import { isAndroid, softKeyboard } from "./keyboard.js";

(() => {
  const say = (news) => window.ReactNativeWebView?.postMessage(JSON.stringify(news));
  const screen = new window.Terminal({
    fontSize: 12,
    fontFamily: "ui-monospace, Menlo, 'Roboto Mono', monospace",
    cursorBlink: true,
    scrollback: 5000,
    screenReaderMode: true,
    // Dark blue and dark red are read on a dark screen too.
    minimumContrastRatio: 4.5,
    theme: {
      background: "#10141b",
      foreground: "#e6e9ef",
      cursor: "#e6e9ef",
      cursorAccent: "#10141b",
      selectionBackground: "#3b4a66",
    },
    // A program could write a link that says one address and leads to another.
    linkHandler: { activate: () => {} },
  });
  const fit = new window.FitAddon.FitAddon();
  screen.loadAddon(fit);
  screen.open(document.getElementById("screen"));

  if (screen.textarea && isAndroid(navigator.userAgent))
    softKeyboard(screen.textarea, (text) => screen.input(text));

  // What it showed before holds questions of programs, which this screen would answer a second time.
  let quiet = false;
  const size = () => say({ kind: "size", cols: screen.cols, rows: screen.rows });
  screen.onData((text) => {
    if (!quiet) say({ kind: "typed", text });
  });
  screen.onResize(size);
  new ResizeObserver(() => fit.fit()).observe(document.getElementById("screen"));

  window.bragnan = {
    label(text) {
      screen.textarea?.setAttribute("aria-label", text);
    },
    back() {
      quiet = true;
    },
    show(base64) {
      const raw = atob(base64);
      const bytes = new Uint8Array(raw.length);
      for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
      screen.write(bytes, () => {
        quiet = false;
      });
    },
    /** A key of the row under the screen; editors ask for the arrows in another form. */
    key(text) {
      const other = screen.modes.applicationCursorKeysMode && /^\x1b\[[ABCD]$/.test(text);
      screen.input(other ? text.replace("[", "O") : text);
      screen.focus();
    },
    /** As a paste: the program that runs sees a text, not keys. */
    paste(text) {
      screen.paste(text);
      screen.focus();
    },
    focus() {
      screen.focus();
    },
  };
  fit.fit();
  say({ kind: "page" });
  size();
})();
