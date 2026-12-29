"use client";

import { Button, Modal, PasswordInput } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconHandFinger, IconHandOff, IconSend } from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import {
  type ClipboardEvent,
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
  type WheelEvent,
  useEffect,
  useRef,
  useState,
} from "react";
import { sendBrowserInput, useBrowserControl, useRunBrowser } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { keyFor, piecesOf } from "@/lib/liveBrowser";
import { useUi } from "@/lib/store";
import { useHoldsEscape } from "./FormModal";
import { Explained } from "./Explain";
import { type AskedFiles, LiveFiles, useGiveFiles } from "./LiveFiles";
import { Notice } from "./Notice";

interface Frame {
  /** `null` from a browser that draws no page (ADR-0153). */
  src: string | null;
  width: number;
  height: number;
  url: string;
  title: string;
}

/**
 * The live view of a run's browser (BR-002): pictures of the page as the assistant works, and
 * control on demand, to sign in, solve a CAPTCHA or check before it goes on. What the person
 * types goes to the page only; nothing of it is kept.
 */
export function LiveBrowser({
  runId,
  opened,
  onClose,
  reason,
}: {
  runId: string;
  opened: boolean;
  onClose: () => void;
  /** What the assistant asked the person to do, when it handed the browser over. */
  reason?: string;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("live");
  const tc = useTranslations();
  const format = useFormatter();
  const state = useRunBrowser(runId, opened);
  const control = useBrowserControl(runId);
  const [frame, setFrame] = useState<Frame | null>(null);
  const [ended, setEnded] = useState(false);
  // What the page asks files for, since the person pressed something in it.
  const [asks, setAsks] = useState<AskedFiles | null>(null);
  // One stream of pictures per try: the browser may still be starting, or be opened again.
  const [attempt, setAttempt] = useState(0);
  const open = state.data?.open;
  const [typed, setTyped] = useState("");
  const surface = useRef<HTMLDivElement>(null);
  const wheel = useRef(0);
  const mine = state.data?.control === "person";
  const blank = frame !== null && frame.src === null;
  // While the person drives, Escape goes to the page.
  useHoldsEscape(opened, mine ? undefined : onClose);
  // The sphere says who drives; given back, Bragnan goes on working.
  useEffect(() => {
    if (!mine) return;
    useUi.getState().setPresence("humanControl");
    return () => {
      const { presence, setPresence } = useUi.getState();
      if (presence === "humanControl") setPresence("working");
    };
  }, [mine]);

  useEffect(() => {
    if (!opened) return;
    const source = new EventSource(`/api/v1/runs/${runId}/browser/frames`, { withCredentials: true });
    source.addEventListener("frame", (e) => {
      const f = JSON.parse((e as MessageEvent<string>).data) as {
        type: string;
        data: string;
        width: number;
        height: number;
        url: string;
        title: string;
      };
      setFrame({
        src: f.data ? `data:${f.type};base64,${f.data}` : null,
        width: f.width,
        height: f.height,
        url: f.url,
        title: f.title,
      });
    });
    source.addEventListener("files", (e) =>
      setAsks(JSON.parse((e as MessageEvent<string>).data) as AskedFiles | null),
    );
    source.addEventListener("control", () => void state.refetch());
    const over = () => {
      source.close();
      setEnded(true);
      setAsks(null);
      void state.refetch();
    };
    source.addEventListener("end", over);
    source.onerror = () => {
      if (source.readyState === EventSource.CLOSED) over();
    };
    return () => source.close();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- one stream per try
  }, [opened, runId, attempt]);
  // Its pictures stopped while the request has a browser: they are asked for again.
  useEffect(() => {
    if (!opened || !ended || !open) return;
    const again = setTimeout(() => {
      setEnded(false);
      setAttempt((n) => n + 1);
    }, 1_500);
    return () => clearTimeout(again);
  }, [opened, ended, open]);

  const onError = (e: unknown) =>
    notifications.show({
      message: errorMessage(e, tc),
      color: "red",
      closeButtonProps: { "aria-label": tc("common.close") },
    });
  const onPage = (r: { url: string; title: string }) =>
    setFrame((f) => (f ? { ...f, url: r.url, title: r.title } : f));
  const files = useGiveFiles(runId, mine ? asks : null, { onError, onPage });
  const send = (input: Parameters<typeof sendBrowserInput>[1]) => {
    files.forget();
    return sendBrowserInput(runId, input).then(onPage).catch(onError);
  };
  /** A text of any length, in the order it was written. */
  const write = async (text: string) => {
    for (const piece of piecesOf(text)) await send({ kind: "text", text: piece });
  };
  /** Files dropped or pasted on the page: for its button that asks for them, and nothing without it. */
  const hand = (list: FileList) => {
    if (asks) files.fromDevice(Array.from(list));
    else
      notifications.show({
        message: t("files.notAsked"),
        color: "yellow",
        closeButtonProps: { "aria-label": tc("common.close") },
      });
  };
  const onPaste = (e: ClipboardEvent) => {
    if (!mine) return;
    e.preventDefault();
    if (e.clipboardData.files.length) hand(e.clipboardData.files);
    else void write(e.clipboardData.getData("text/plain"));
  };
  const onDrop = (e: DragEvent) => {
    // Never the page of the app itself, which the browser would leave for the file.
    e.preventDefault();
    if (mine && e.dataTransfer.files.length) hand(e.dataTransfer.files);
  };

  /** The keys go to the page. The window stays where it is: what to do there, and giving it back, would leave the screen. */
  const toPage = () => surface.current?.focus({ preventScroll: true });

  /** Viewport coordinates of a point of the picture. */
  const at = (e: { clientX: number; clientY: number; currentTarget: EventTarget }) => {
    const box = e.currentTarget instanceof Element ? e.currentTarget.getBoundingClientRect() : null;
    if (!box || !frame) return null;
    return {
      x: Math.round(((e.clientX - box.left) / box.width) * frame.width),
      y: Math.round(((e.clientY - box.top) / box.height) * frame.height),
    };
  };
  const onClick = (e: MouseEvent<HTMLImageElement>) => {
    if (!mine) return;
    const p = at(e);
    if (p) void send({ kind: "click", ...p, count: e.detail === 2 ? 2 : 1 });
    toPage();
  };
  const onWheel = (e: WheelEvent<HTMLImageElement>) => {
    if (!mine) return;
    // One turn every 150 ms at most.
    const now = Date.now();
    if (now - wheel.current < 150) return;
    wheel.current = now;
    const p = at(e);
    if (p) void send({ kind: "wheel", ...p, delta: Math.max(-2000, Math.min(2000, e.deltaY)) });
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (!mine) return;
    const k = keyFor(e);
    if (!k) return;
    e.preventDefault();
    void send("key" in k ? { kind: "key", key: k.key } : { kind: "text", text: k.text });
  };

  const take = (v: boolean) =>
    control.mutate(v, {
      onSuccess: () => {
        if (v) toPage();
      },
      onError,
    });
  const until = state.data?.control_until ? new Date(state.data.control_until) : null;

  return (
    <Modal
      opened={opened}
      onClose={onClose}
      size="min(1320px, 96vw)"
      radius="lg"
      closeOnEscape={false}
      closeButtonProps={{ "aria-label": tc("common.close") }}
      title={<span className="text-lg font-semibold">{t("title")}</span>}
    >
      <div className="flex flex-col gap-3" data-testid="live-browser">
        {/* What to do and who drives stay in sight while the page goes by. */}
        <div className="sticky top-[60px] z-10 -mx-4 flex flex-col gap-2 bg-surface px-4 pb-1">
          {reason && (
            <p
              // Scrolls when it is long: with the keyboard too.
              tabIndex={0}
              className="m-0 max-h-[24dvh] overflow-y-auto whitespace-pre-wrap rounded-xl border border-accent/40 bg-bg p-3 text-sm [overflow-wrap:anywhere]"
              data-testid="live-reason"
            >
              {t("asked", { reason })}
            </p>
          )}
          <div className="flex flex-wrap items-center gap-3">
            <p className="m-0 words text-xs text-muted" aria-live="polite">
              <span className="font-medium text-ink">{frame?.title || t("untitled")}</span>
              {frame?.url && <span className="ms-2 break-all">{frame.url}</span>}
            </p>
            {open && !blank && (
              <Explained info={tips(mine ? "browser.giveBack" : "browser.take")}>
                <Button
                  size="compact-sm"
                  variant={mine ? "default" : "filled"}
                  leftSection={mine ? <IconHandOff size={16} /> : <IconHandFinger size={16} />}
                  loading={control.isPending}
                  onClick={() => take(!mine)}
                >
                  {mine ? t("giveBack") : t("take")}
                </Button>
              </Explained>
            )}
          </div>
          <p className="m-0 text-xs text-muted" aria-live="polite" data-testid="live-status">
            {open === false
              ? t("ended")
              : mine
                ? t("yours", { time: until ? format.dateTime(until, { timeStyle: "short" }) : "" })
                : t(blank ? "agentAlone" : "agent")}
          </p>
          {mine && asks && <LiveFiles key={asks.id} asks={asks} files={files} />}
          {mine && !asks && files.given && (
            <Notice tone="ok" role="status">
              {t("files.given", { site: files.given })}
            </Notice>
          )}
        </div>
        <div
          ref={surface}
          tabIndex={mine ? 0 : -1}
          onKeyDown={onKeyDown}
          onPaste={onPaste}
          onDragOver={(e) => e.preventDefault()}
          onDrop={onDrop}
          aria-label={mine ? t("surface") : undefined}
          className={`overflow-hidden rounded-xl border bg-surface-2 outline-none ${
            mine ? "border-accent focus-visible:ring-2 focus-visible:ring-accent" : "border-line"
          }`}
        >
          {frame?.src ? (
            // eslint-disable-next-line @next/next/no-img-element -- a stream of data: URLs
            <img
              src={frame.src}
              width={frame.width}
              height={frame.height}
              alt={t("picture", { title: frame.title || t("untitled") })}
              draggable={false}
              onClick={onClick}
              onWheel={onWheel}
              className={`block h-auto w-full select-none ${mine ? "cursor-pointer" : "cursor-[inherit]"}`}
            />
          ) : (
            <p className="m-0 grid aspect-[16/10] place-items-center p-4 text-center text-sm text-muted">
              {open === false ? t("ended") : t(blank ? "blank" : "waiting")}
            </p>
          )}
        </div>
        {mine && (
          <form
            className="flex items-end gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (!typed) return;
              void write(typed);
              setTyped("");
            }}
          >
            {/* Hidden as typed: it is often a password. */}
            <PasswordInput
              className="flex-1"
              label={t("type")}
              description={t("typeHint")}
              value={typed}
              onChange={(e) => setTyped(e.currentTarget.value)}
              autoComplete="off"
            />
            <Button type="submit" variant="light" leftSection={<IconSend size={16} />}>
              {t("send")}
            </Button>
          </form>
        )}
        <p className="m-0 text-[11px] text-muted">{t("privacy")}</p>
      </div>
    </Modal>
  );
}
