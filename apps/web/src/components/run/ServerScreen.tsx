"use client";

import { ActionIcon, Button, Modal, Tooltip, useComputedColorScheme } from "@mantine/core";
import { ApiError } from "@bragnan/sdk";
import { IconAppWindow, IconArrowsMaximize, IconArrowsMinimize } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { useOffered } from "@/lib/access";
import { callFromMcpScreen, mcpScreenPage, useMcpScreen, type McpScreen } from "@/lib/api";
import {
  MAX_IN_FLIGHT,
  REVISION,
  answer,
  lookOf,
  notice,
  readScreen,
  refuse,
  screenHeight,
  type ScreenId,
  type ScreenRequest,
} from "@/lib/screenBridge";
import { useUi } from "@/lib/store";

/** Refused by the person, or by Bragnan for them. */
const REFUSED = -32000;

/** What the page wants to do, that the person allows or not. */
type Pending = { resolve: (yes: boolean) => void } & (
  { kind: "tool"; name: string } | { kind: "link"; url: string }
);

/**
 * The screen of a connected service in an answer (MCP Apps, ADR-0165): its page in a frame without an origin,
 * a cookie or a way to this page, which gets the result it was made for and nothing else. What it calls goes
 * through the person's rules, what it writes waits in the message box, and what it opens is shown first.
 */
export function ServerScreen({ id }: { id: string }) {
  // Turned off by the administrator: the answer has its text.
  return useOffered("mcp_screens") ? <Shown id={id} /> : null;
}

function Shown({ id }: { id: string }) {
  const t = useTranslations("run.screen");
  const { data, error } = useMcpScreen(id);
  if (error)
    return (
      <p className="m-0 rounded-xl border border-dashed border-line px-3 py-2 text-xs text-muted">
        {error instanceof ApiError && error.status === 404 ? t("gone") : t("failed")}
      </p>
    );
  if (!data) return null;
  return <Screen screen={data} />;
}

function Screen({ screen }: { screen: McpScreen }) {
  const t = useTranslations("run.screen");
  const tApp = useTranslations("apps.frame");
  const tFull = useTranslations("answer");
  const tc = useTranslations("common");
  const locale = useLocale();
  const theme = useComputedColorScheme("dark");
  const draftRequest = useUi((s) => s.draftRequest);
  const box = useRef<HTMLElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);
  const [height, setHeight] = useState(320);
  const [full, setFull] = useState(false);
  const [pending, setPending] = useState<Pending | null>(null);
  const inFlight = useRef(0);
  /** What the page said it can be shown as; `null`: it said nothing, only its place in the answer is sure. */
  const modes = useRef<string[] | null>(null);
  const latest = useRef({ full, locale, theme });
  useEffect(() => {
    latest.current = { full, locale, theme };
  });

  const send = (message: object) =>
    // The origin of the frame is opaque, so it cannot be named: the message goes to its window alone.
    frame.current?.contentWindow?.postMessage(message, "*");

  /** In front of everything, without moving the frame in the page: it would start again. */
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
    send(notice("ui/notifications/host-context-changed", { displayMode: on ? "fullscreen" : "inline" }));
  };

  const heard = async (req: ScreenRequest) => {
    const allowed = (what: { kind: "tool"; name: string } | { kind: "link"; url: string }) =>
      new Promise<boolean>((resolve) => setPending({ ...what, resolve }));
    switch (req.type) {
      case "initialize":
        modes.current = req.modes;
        send(
          answer(req.id, {
            protocolVersion: REVISION,
            hostInfo: { name: "Bragnan", version: "1" },
            hostCapabilities: { openLinks: {}, serverTools: {}, sandbox: {} },
            hostContext: {
              ...context(latest.current),
              displayMode: latest.current.full ? "fullscreen" : "inline",
              availableDisplayModes: ["inline", "fullscreen"],
              containerDimensions: { maxHeight: 1200 },
              timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
              platform: "web",
            },
          }),
        );
        return;
      case "initialized":
        // Only now may it be told anything: what the tool was given, then what it gave.
        send(notice("ui/notifications/tool-input", { arguments: screen.arguments }));
        send(notice("ui/notifications/tool-result", screen.result));
        return;
      case "ping":
        send(answer(req.id, {}));
        return;
      case "size":
        setHeight(screenHeight(req.height));
        return;
      case "refuse":
        send(refuse(req.id, req.code, req.message));
        return;
      case "mode": {
        const can = modes.current?.includes(req.mode) ?? false;
        if (can && (req.mode === "fullscreen" || req.mode === "inline")) enlarge(req.mode === "fullscreen");
        const now = can && ["fullscreen", "inline"].includes(req.mode) ? req.mode : undefined;
        send(answer(req.id, { mode: now ?? (latest.current.full ? "fullscreen" : "inline") }));
        return;
      }
      case "message":
        // Never sent by itself: the page is not the person.
        draftRequest(req.text);
        send(answer(req.id, {}));
        return;
      case "link":
        await once(req.id, async () => {
          if (!(await allowed({ kind: "link", url: req.url }))) throw new Error(t("linkDeclined"));
          return {};
        });
        return;
      case "call":
        await once(req.id, async () => {
          let out = await callFromMcpScreen(screen.id, req.tool, req.args, false);
          if (out.status === "confirm") {
            if (!(await allowed({ kind: "tool", name: out.title ?? req.tool })))
              throw new Error(tApp("declined"));
            out = await callFromMcpScreen(screen.id, req.tool, req.args, true);
          }
          return (out.result ?? {}) as object;
        });
    }
  };

  /** One thing the page asks and waits for: a few at once, never without end. */
  const once = async (id: ScreenId, act: () => Promise<object>) => {
    if (inFlight.current >= MAX_IN_FLIGHT) return void send(refuse(id, REFUSED, tApp("busy")));
    inFlight.current += 1;
    try {
      send(answer(id, await act()));
    } catch (e) {
      send(refuse(id, REFUSED, e instanceof Error && e.message ? e.message : tApp("failed")));
    } finally {
      inFlight.current -= 1;
    }
  };

  const hear = useRef(heard);
  useEffect(() => {
    hear.current = heard;
  });
  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      if (!frame.current || event.source !== frame.current.contentWindow || event.origin !== "null") return;
      const req = readScreen(event.data);
      if (req) void hear.current(req);
    };
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, []);

  // The colours or the language changed while it is open.
  useEffect(() => {
    frame.current?.contentWindow?.postMessage(
      notice("ui/notifications/host-context-changed", context({ locale, theme })),
      "*",
    );
  }, [locale, theme]);

  useEffect(() => {
    if (!full) return;
    const leave = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      box.current?.hidePopover();
      box.current?.removeAttribute("popover");
      setFull(false);
    };
    window.addEventListener("keydown", leave, true);
    return () => window.removeEventListener("keydown", leave, true);
  }, [full]);

  const decide = (yes: boolean) => {
    // Opened by the press itself: a browser stops a page that opens later.
    if (yes && pending?.kind === "link") window.open(pending.url, "_blank", "noopener,noreferrer");
    pending?.resolve(yes);
    setPending(null);
  };
  const { server } = screen;

  return (
    <figure
      ref={box}
      data-testid="server-screen"
      className={
        full
          ? "fixed inset-0 m-0 flex h-dvh max-h-none w-dvw max-w-none flex-col gap-2 border-0 bg-bg p-3 text-ink"
          : "m-0 flex flex-col gap-2"
      }
    >
      <figcaption className="flex items-center gap-2 text-xs text-muted">
        <IconAppWindow size={15} className="shrink-0" aria-hidden="true" />
        <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
          <span className="text-ink">{t("title", { server })}</span>
          {screen.sites.length > 0 && ` · ${t("sites", { sites: screen.sites.join(", ") })}`}
        </span>
        <Tooltip label={full ? tFull("smaller") : tFull("fullScreen")}>
          <ActionIcon
            size="sm"
            variant="subtle"
            aria-label={`${full ? tFull("smaller") : tFull("fullScreen")}: ${server}`}
            onClick={() => enlarge(!full)}
          >
            {full ? (
              <IconArrowsMinimize size={14} aria-hidden="true" />
            ) : (
              <IconArrowsMaximize size={14} aria-hidden="true" />
            )}
          </ActionIcon>
        </Tooltip>
      </figcaption>
      <iframe
        ref={frame}
        src={mcpScreenPage(screen.id)}
        title={t("title", { server })}
        // Never `allow-same-origin`: the page would be one of Bragnan's own.
        sandbox="allow-scripts allow-forms"
        referrerPolicy="no-referrer"
        loading="lazy"
        className={`w-full rounded-xl bg-surface ${screen.border === false && !full ? "border-0" : "border border-line"} ${full ? "min-h-0 flex-1" : ""}`}
        style={full ? undefined : { height }}
      />
      <Modal
        opened={pending !== null}
        onClose={() => decide(false)}
        title={pending?.kind === "link" ? t("linkTitle") : tApp("confirmTitle")}
        centered
        // In front of the screen when it takes the whole window, which is above every other window.
        withinPortal={!full}
        closeButtonProps={{ "aria-label": tc("close") }}
      >
        <div className="flex flex-col gap-4">
          <p className="m-0 text-sm">
            {pending?.kind === "tool" && t("wants", { server, tool: pending.name })}
            {pending?.kind === "link" && t("opens", { server })}
          </p>
          {pending?.kind === "link" && (
            <p className="m-0 rounded-lg bg-surface-2 px-3 py-2 text-xs [overflow-wrap:anywhere]" dir="ltr">
              {pending.url}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <Button variant="default" onClick={() => decide(false)}>
              {pending?.kind === "link" ? tc("cancel") : tApp("deny")}
            </Button>
            <Button onClick={() => decide(true)}>
              {pending?.kind === "link" ? t("open") : tApp("allow")}
            </Button>
          </div>
        </div>
      </Modal>
    </figure>
  );
}

/** The language, the colours and the shapes of Bragnan, for the page to look like it. */
function context({ locale, theme }: { locale: string; theme: "light" | "dark" }) {
  const style = getComputedStyle(document.documentElement);
  return {
    theme,
    locale,
    styles: { variables: lookOf((name) => style.getPropertyValue(name)) },
  };
}
