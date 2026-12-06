"use client";

import { Button, Modal, useComputedColorScheme } from "@mantine/core";
import { ApiError } from "@bragnan/sdk";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { appFileUrl, callAppTool } from "@/lib/api";
import { MAX_IN_FLIGHT, PROTOCOL, frameHeight, parseRequest } from "./bridge";

type Pending = { title: string; resolve: (yes: boolean) => void };

/**
 * An app's interface (PL-005): its page in a sandboxed frame with an opaque origin, no network
 * (its CSP) and no way to leave Bragnan's origin (this page's `frame-src 'self'`). It can only ask
 * for its own tools through the message bridge; tools the person's rules would ask about wait for
 * their confirmation here.
 */
export function AppFrame({
  appId,
  checksum,
  entry,
  title,
}: {
  appId: string;
  checksum: string;
  entry: string;
  title: string;
}) {
  const t = useTranslations("apps.frame");
  const tc = useTranslations("common");
  const locale = useLocale();
  const theme = useComputedColorScheme("dark");
  const frame = useRef<HTMLIFrameElement>(null);
  const [height, setHeight] = useState(420);
  const [pending, setPending] = useState<Pending | null>(null);
  const inFlight = useRef(0);
  const context = useRef({ locale, theme });

  useEffect(() => {
    const send = (message: object) =>
      // The frame's origin is opaque ("null"), so it cannot be named as a target: the message
      // goes to this frame's window only, and the page around it never accepts replies.
      frame.current?.contentWindow?.postMessage({ bragnan: PROTOCOL, ...message }, "*");
    const confirm = (title: string) => new Promise<boolean>((resolve) => setPending({ title, resolve }));

    const onMessage = async (event: MessageEvent) => {
      if (!frame.current || event.source !== frame.current.contentWindow || event.origin !== "null") return;
      const req = parseRequest(event.data);
      if (!req) return;
      if (req.type === "ready") {
        send({ type: "context", app_id: appId, ...context.current });
        return;
      }
      if (req.type === "resize") {
        setHeight(frameHeight(req.height));
        return;
      }
      if (inFlight.current >= MAX_IN_FLIGHT) {
        send({ id: req.id, error: t("busy") });
        return;
      }
      inFlight.current += 1;
      try {
        let out = await callAppTool(appId, req.tool, req.args, false);
        if (out.status === "confirm") {
          if (!(await confirm(out.title ?? req.tool))) {
            send({ id: req.id, error: t("declined") });
            return;
          }
          out = await callAppTool(appId, req.tool, req.args, true);
        }
        send({ id: req.id, ok: { content: out.content ?? "", summary: out.summary ?? "" } });
      } catch (e) {
        send({ id: req.id, error: e instanceof ApiError ? e.message : t("failed") });
      } finally {
        inFlight.current -= 1;
      }
    };
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, [appId, t]);

  // Theme or language changed while open: tell the page.
  useEffect(() => {
    context.current = { locale, theme };
    frame.current?.contentWindow?.postMessage(
      { bragnan: PROTOCOL, type: "context", app_id: appId, locale, theme },
      "*",
    );
  }, [appId, locale, theme]);

  const answer = (yes: boolean) => {
    pending?.resolve(yes);
    setPending(null);
  };

  return (
    <>
      <iframe
        ref={frame}
        src={appFileUrl(checksum, entry)}
        title={title}
        sandbox="allow-scripts"
        referrerPolicy="no-referrer"
        className="w-full rounded-xl border border-line bg-bg"
        style={{ height }}
      />
      <Modal
        opened={pending !== null}
        onClose={() => answer(false)}
        title={t("confirmTitle")}
        centered
        closeButtonProps={{ "aria-label": tc("close") }}
      >
        <div className="flex flex-col gap-4">
          <p className="m-0 text-sm">{t("confirmBody", { app: title, tool: pending?.title ?? "" })}</p>
          <div className="flex justify-end gap-2">
            <Button variant="default" onClick={() => answer(false)}>
              {t("deny")}
            </Button>
            <Button onClick={() => answer(true)}>{t("allow")}</Button>
          </div>
        </div>
      </Modal>
    </>
  );
}
