"use client";

import { Loader, Tooltip, useMantineColorScheme, useComputedColorScheme } from "@mantine/core";
import { useElementSize } from "@mantine/hooks";
import { ApiError } from "@bragnan/sdk";
import { useLocale, useTranslations } from "next-intl";
import dynamic from "next/dynamic";
import { useRouter } from "next/navigation";
import { notifications } from "@mantine/notifications";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  uploadFile,
  useAgentReady,
  useCancelRun,
  useInboxCount,
  useMe,
  useSetupStatus,
  useStartRun,
  useSteerRun,
} from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { setLocaleCookie } from "@/lib/locale";
import { useDeepLinks } from "@/lib/deeplinks";
import { useUi } from "@/lib/store";
import { useSpeaking } from "@/lib/speaker";
import { Composer, type OutgoingFile } from "./Composer";
import { Guide } from "./Guide";
import { Header } from "./Header";
import { PanelHost } from "./panels/PanelHost";
import { RadialMenu } from "./RadialMenu";
import { RunResult } from "./RunResult";
import { Sphere } from "./sphere/Sphere";

// Loaded on a first visit, or when reopened from Settings.
const Onboarding = dynamic(() => import("./Onboarding"));

const dotColor: Record<string, string> = {
  waitingConfirmation: "var(--warn)",
  humanControl: "var(--warn)",
  offline: "var(--muted)",
  error: "var(--danger)",
};

export function Presence() {
  const t = useTranslations();
  const router = useRouter();
  const locale = useLocale();
  const me = useMe();
  const setup = useSetupStatus();
  useDeepLinks(!!me.data);
  const presence = useUi((s) => s.presence);
  const setPresence = useUi((s) => s.setPresence);
  const menuOpen = useUi((s) => s.menuOpen);
  const setMenuOpen = useUi((s) => s.setMenuOpen);
  const setInboxOpen = useUi((s) => s.setInboxOpen);
  const setOnboardingOpen = useUi((s) => s.setOnboardingOpen);
  const onboardingOpen = useUi((s) => s.onboardingOpen);
  const offered = useRef(false);
  const inboxCount = useInboxCount();
  const waiting = inboxCount.data?.pending_approvals ?? 0;
  const { setColorScheme } = useMantineColorScheme();
  const scheme = useComputedColorScheme("dark");
  const { ref: area, width } = useElementSize();
  const orbButton = useRef<HTMLButtonElement>(null);
  const agent = useAgentReady();
  const startRun = useStartRun();
  const cancelRun = useCancelRun();
  const steerRun = useSteerRun();
  // The exchange on screen; the next message continues its conversation.
  const [run, setRun] = useState<{
    id: string;
    question: string;
    files: string[];
    conversationId: string;
    /** Sent from here just now: its answer may be read aloud. */
    fresh?: boolean;
  } | null>(null);
  // Attachments go to Files first (progress 0..1), then ride with the message.
  const [uploading, setUploading] = useState<number | null>(null);
  const [running, setRunning] = useState(false);
  // A past request opened from the search.
  useEffect(
    () =>
      useUi.subscribe((state) => {
        if (!state.focusRequest) return;
        setRun({ ...state.focusRequest, files: [] });
        state.setFocusRequest(null);
      }),
    [],
  );
  const onPhase = useCallback((terminal: boolean) => setRunning(!terminal), []);
  // The sphere shows when an answer is being read aloud.
  const speaking = useSpeaking();
  useEffect(() => {
    const { presence, setPresence } = useUi.getState();
    if (speaking) setPresence("speaking");
    else if (presence === "speaking") setPresence("idle");
  }, [speaking]);

  const fail = (e: unknown) =>
    notifications.show({
      message: errorMessage(e, t),
      color: "red",
      closeButtonProps: { "aria-label": t("common.close") },
    });

  /** Resolves to false when the message did not leave. */
  const send = async (text: string, files: OutgoingFile[], newTopic: boolean): Promise<boolean> => {
    const attachments: string[] = [];
    if (files.length > 0) {
      setUploading(0);
      try {
        for (const [i, { file, name }] of files.entries()) {
          const f = await uploadFile(file, { name }, (p) => setUploading((i + p) / files.length));
          attachments.push(f.id);
        }
      } catch (e) {
        fail(e);
        return false;
      } finally {
        setUploading(null);
      }
    }
    let sent: (ok: boolean) => void = () => undefined;
    const left = new Promise<boolean>((resolve) => (sent = resolve));
    startRun.mutate(
      {
        text,
        new_topic: newTopic,
        attachments,
        conversation_id: newTopic ? undefined : run?.conversationId,
      },
      {
        onSuccess: (created) => {
          setRun({
            id: created.run.id,
            question: text,
            files: files.map((f) => f.label),
            conversationId: created.run.conversation_id,
            fresh: true,
          });
          setRunning(true);
          sent(true);
        },
        onError: (e) => {
          fail(e);
          sent(false);
        },
      },
    );
    return left;
  };

  // Route unauthenticated visitors to setup (fresh instance) or sign-in.
  useEffect(() => {
    if (me.error instanceof ApiError && me.error.status === 401 && setup.data) {
      router.replace(setup.data.initialized ? "/login" : "/setup");
    }
  }, [me.error, setup.data, router]);

  // Apply the user's stored preferences (theme, language) and start the guide on first visit.
  useEffect(() => {
    const user = me.data?.user;
    if (!user) return;
    setColorScheme(user.theme === "system" ? "auto" : (user.theme as "light" | "dark"));
    if (user.locale !== locale) {
      setLocaleCookie(user.locale);
      router.refresh();
    }
    // First visit: the setup assistant, then the guide (started when the assistant closes).
    if (!user.onboarding_done && !offered.current) {
      offered.current = true;
      setOnboardingOpen(true);
    }
  }, [me.data, locale, router, setColorScheme, setOnboardingOpen]);

  // Back from linking an account at the sign-in provider (the outcome is in the URL fragment).
  useEffect(() => {
    if (!me.data) return;
    const outcome = new URLSearchParams(window.location.hash.slice(1)).get("oidc");
    if (!outcome) return;
    window.history.replaceState(null, "", window.location.pathname);
    useUi.getState().openSettings("security");
    const linked = outcome === "linked";
    notifications.show({
      message: t(linked ? "sso.linked" : outcome === "taken" ? "sso.taken" : "sso.failed"),
      color: linked ? "accent" : "red",
      closeButtonProps: { "aria-label": t("common.close") },
    });
  }, [me.data, t]);

  // Back from signing in at another service (email provider, MCP server): `#oauth=…&section=…`.
  useEffect(() => {
    if (!me.data) return;
    const params = new URLSearchParams(window.location.hash.slice(1));
    const outcome = params.get("oauth");
    if (!outcome) return;
    window.history.replaceState(null, "", window.location.pathname);
    const section = params.get("section");
    useUi.getState().openSettings(section === "email" || section === "mcp" ? section : "connections");
    const connected = outcome === "connected";
    const key = `oauth.outcome.${outcome}`;
    notifications.show({
      message: connected ? t("oauth.outcome.connected") : t.has(key) ? t(key) : t("oauth.outcome.failed"),
      color: connected ? "accent" : "red",
      closeButtonProps: { "aria-label": t("common.close") },
    });
  }, [me.data, t]);

  // Offline indicator.
  useEffect(() => {
    const sync = () => setPresence(navigator.onLine ? "idle" : "offline");
    window.addEventListener("online", sync);
    window.addEventListener("offline", sync);
    sync();
    return () => {
      window.removeEventListener("online", sync);
      window.removeEventListener("offline", sync);
    };
  }, [setPresence]);

  // Escape closes the orbital menu from anywhere on the stage.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && useUi.getState().menuOpen && !useUi.getState().panel) setMenuOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setMenuOpen]);

  if (!me.data) {
    return (
      <main className="grid min-h-dvh place-items-center" aria-busy="true">
        <Loader color="accent" aria-label={t("common.loading")} />
      </main>
    );
  }

  const name = me.data.user.display_name.split(" ")[0];

  return (
    <>
      <Header />
      <main
        className={`relative isolate flex flex-col items-center justify-center px-5 max-sm:px-4 ${
          // A conversation fits the viewport exactly: the reply card takes the room left and scrolls.
          run
            ? "h-dvh pb-[176px] pt-[76px] max-sm:pb-[186px] max-sm:pt-[64px]"
            : "min-h-dvh pb-[150px] pt-[90px] max-sm:pb-[170px] max-sm:pt-[70px]"
        }`}
      >
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 -z-10"
          style={{ background: "radial-gradient(ellipse at 50% 43%, var(--orb-glow), transparent 42%)" }}
        />
        <div
          ref={area}
          className={`relative grid aspect-square shrink-0 place-items-center transition-[width] duration-500 ${
            run
              ? "w-[min(220px,48vw,26dvh)]"
              : "-mt-4 w-[min(510px,92vw)] max-sm:mt-0 max-sm:w-[min(390px,94vw)]"
          }`}
        >
          <div className="relative z-[2] grid aspect-square w-[61%] place-items-center">
            <button
              ref={orbButton}
              type="button"
              aria-label={menuOpen ? t("menu.close") : t("menu.open")}
              aria-expanded={menuOpen}
              aria-haspopup="menu"
              onClick={() => setMenuOpen(!menuOpen)}
              className="relative grid aspect-square w-full place-items-center rounded-full p-0 drop-shadow-[0_0_32px_#8e73eb30] transition-transform duration-400 hover:scale-[1.025]"
            >
              <Sphere state={presence} theme={scheme === "light" ? "light" : "dark"} />
            </button>
            {waiting > 0 && !menuOpen && (
              // Actions waiting for an answer, from any run: opens the inbox where they can be answered.
              <Tooltip label={t("presence.approvals", { count: waiting })}>
                <button
                  type="button"
                  data-testid="sphere-approvals"
                  aria-label={t("presence.approvals", { count: waiting })}
                  onClick={() => {
                    setMenuOpen(false);
                    setInboxOpen(true);
                  }}
                  className="absolute right-[8%] top-[8%] z-[3] grid h-7 min-w-7 place-items-center rounded-full bg-[var(--warn)] px-2 text-[13px] font-semibold text-[var(--bg)] shadow-[0_0_14px_var(--warn)] transition-transform hover:scale-110"
                >
                  {waiting > 99 ? "99+" : waiting}
                </button>
              </Tooltip>
            )}
          </div>
          <RadialMenu areaSize={width} orbButton={orbButton} />
        </div>
        <div
          className="mt-3 flex shrink-0 items-center justify-center gap-2 text-xs text-muted"
          role="status"
          aria-live="polite"
        >
          <span
            className="h-[7px] w-[7px] rounded-full"
            style={{
              background: dotColor[presence] ?? "var(--ok)",
              boxShadow: `0 0 10px ${dotColor[presence] ?? "var(--ok)"}`,
            }}
          />
          <span>{t(`presence.state.${presence}`)}</span>
        </div>
        {run ? (
          <RunResult
            key={run.id}
            runId={run.id}
            question={run.question}
            files={run.files}
            onPhase={onPhase}
            speak={run.fresh}
          />
        ) : (
          <>
            <h1 className="mb-1.5 mt-4 text-center text-[clamp(25px,4vw,36px)] font-medium tracking-[-1.35px]">
              {name ? t("presence.greetingNamed", { name }) : t("presence.greeting")}
            </h1>
            <p className="m-0 text-center text-[13px] text-muted">{t("presence.hint")}</p>
          </>
        )}
      </main>
      <Composer
        canSend={agent.ready || agent.loading}
        busy={running || startRun.isPending || uploading !== null}
        locale={locale}
        attachments
        uploading={uploading}
        onSend={send}
        onOpenRecent={(r) =>
          setRun({ id: r.run_id, question: r.question, files: [], conversationId: r.conversation_id })
        }
        onStop={() => run && cancelRun.mutate(run.id)}
        onSteer={(text) =>
          run &&
          steerRun.mutate(
            { id: run.id, text },
            {
              onSuccess: () =>
                notifications.show({
                  message: t("run.steered"),
                  color: "accent",
                  closeButtonProps: { "aria-label": t("common.close") },
                }),
              onError: (e) =>
                notifications.show({
                  message: errorMessage(e, t),
                  color: "red",
                  closeButtonProps: { "aria-label": t("common.close") },
                }),
            },
          )
        }
      />
      <PanelHost />
      {onboardingOpen && <Onboarding />}
      <Guide />
    </>
  );
}
