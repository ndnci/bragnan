"use client";

import { Loader, Tooltip, useMantineColorScheme, useComputedColorScheme } from "@mantine/core";
import { useElementSize, useMediaQuery } from "@mantine/hooks";
import { ApiError, type Schemas } from "@bragnan/sdk";
import { useLocale, useTranslations } from "next-intl";
import dynamic from "next/dynamic";
import { useRouter } from "next/navigation";
import { notifications } from "@mantine/notifications";
import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type ComponentProps } from "react";
import { can, useOffered } from "@/lib/access";
import {
  uploadFile,
  useAgentReady,
  useCancelRun,
  useDeletePrivate,
  useInboxCount,
  useMe,
  requestQuery,
  useRequest,
  useRetryRun,
  useSetupStatus,
  useStartRun,
  useSteerRun,
  modelChoiceKeys,
} from "@/lib/api";
import { useCards, useLiveCards, useTopic } from "@/lib/board";
import { errorMessage, saidHere } from "@/lib/errors";
import { setLocaleCookie } from "@/lib/locale";
import { useAddress } from "@/lib/address";
import { useOfflineCopy } from "@/lib/offline/ready";
import { useSeen } from "@/lib/seen";
import { useGrowSmoothly } from "@/lib/growSmoothly";
import { takeFragment } from "@/lib/fragment";
import { takeNext } from "@/lib/nextPage";
import { HOME, routeOf, signInPath } from "@/lib/routes";
import { stillThere } from "@bragnan/client/draft";
import { NO_OPTIONS, type RequestOptions } from "@bragnan/client/requestLimits";
import type { Private } from "@/lib/requestLimits";
import { topicWays } from "@bragnan/client/topic";
import { useZoneQuestion } from "@/lib/deviceZone";
import { usePhone } from "@/lib/screen";
import { useSwipe } from "@/lib/swipe";
import { arrangement, settingsOf } from "@/lib/layouts";
import { forgetOne } from "@/lib/runsOver";
import { useCardsOpen, useShownLayout, useSphere } from "@/lib/preferences";
import { useUi, type ShownRequest } from "@/lib/store";
import { useSpeaking } from "@/lib/speaker";
import { shownPresence, speechTopics } from "@/lib/speech";
import { useWake } from "@/lib/wake";
import { WakeWatcher } from "./wake/WakeWatcher";
import { OrbSpin } from "@bragnan/presence/orbSpin";
import { signalUniverse } from "@bragnan/presence/universe";
import { Composer, type OutgoingFile } from "./Composer";
import { confirmAction } from "./Confirm";
import { choicePlace } from "./composer/ModelPicker";
import { useCurrentWorkspace } from "./WorkspaceIcon";
import { FirstWays } from "./FirstWays";
import { Guide } from "./Guide";
import { Header } from "./Header";
import { HomePins } from "./HomePins";
import { PagesScreen } from "./pages/PagesScreen";
import { PanelHost } from "./panels/PanelHost";
import { useNotify } from "./panels/ui";
import { LateWork } from "./LateWork";
import { ServerState } from "./ServerState";
import { SubscriptionReturn } from "./panels/Subscriptions";
import { PointerLight } from "./PointerLight";
import { RadialMenu } from "./RadialMenu";
import { CardNews } from "./requests/RequestCards";
import { RequestPill } from "./requests/RequestPill";
import { NewConversation, RequestRail, useRequestsThere } from "./requests/RequestRail";
import { RunResult } from "./RunResult";
import { Beside } from "./thread/Beside";
import { Thread } from "./thread/Thread";
import { makeProjection } from "./hologram/paper";
import { Orb } from "./sphere/Orb";
import { SphereSpeech, type Speech } from "./sphere/SphereSpeech";
import { useTint } from "@/lib/accent";
import { sphereTargets, stateColor as colorOf } from "@bragnan/presence/states";
import { Universe } from "./universe/Universe";
import "./layouts/home.css";

const Interpreter = dynamic(() => import("./interpreter/Interpreter"));
const TalkWindow = dynamic(() => import("./talk/TalkWindow"));
// Loaded on a first visit, or when reopened from Settings.
const Onboarding = dynamic(() => import("./Onboarding"));

/** The sphere's area at its full size: smaller when the composer is tall or the window low, so the greeting stays above it. */
const OPEN_SIZE = "w-[clamp(130px,calc(100dvh-var(--composer-height,150px)-170px),min(510px,92vw))]";
/** The same, less the room of what is under the greeting (FirstWays, HomePins), which leaves when the menu opens. */
const REST_SIZE =
  "w-[clamp(130px,calc(100dvh-var(--composer-height,150px)-var(--first-ways,0px)-var(--home-pins,0px)-170px),min(510px,92vw))]";

const noopSubscribe = () => () => {};

/** The exchange on screen, alone or among those of its topic. */
function InThread({ on, children, ...thread }: { on: boolean } & ComponentProps<typeof Thread>) {
  return on ? <Thread {...thread}>{children}</Thread> : children;
}

/** `opening`: the request the address asked the server for, until the app has read the address. */
export function Presence({ opening }: { opening?: string }) {
  const t = useTranslations();
  const router = useRouter();
  const locale = useLocale();
  const me = useMe();
  const setup = useSetupStatus();
  useOfflineCopy({ signedIn: !!me.data, offered: useOffered("offline_copies"), locale });
  useAddress();
  useSeen();
  const presence = useUi((s) => s.presence);
  const setPresence = useUi((s) => s.setPresence);
  const menuOpen = useUi((s) => s.menuOpen);
  const setMenuOpen = useUi((s) => s.setMenuOpen);
  const setInboxOpen = useUi((s) => s.setInboxOpen);
  const setOnboardingOpen = useUi((s) => s.setOnboardingOpen);
  const onboardingOpen = useUi((s) => s.onboardingOpen);
  const interpreting = useUi((s) => s.route.panel === null && !!s.route.interpreter);
  const talking = useUi((s) => s.route.panel === null && !!s.route.talk);
  const pages = useUi((s) => s.home.pages);
  const offered = useRef(false);
  const inboxCount = useInboxCount();
  const waiting = (inboxCount.data?.pending_approvals ?? 0) + (inboxCount.data?.pending_proposals ?? 0);
  const { colorScheme, setColorScheme } = useMantineColorScheme();
  const scheme = useComputedColorScheme("dark");
  // The size of the sphere's area with the menu open, measured on a stand-in that always has it:
  // the menu chooses between its circle and its list from that size, not from a sphere still growing.
  const { ref: openArea, width: openSize } = useElementSize();
  const area = useRef<HTMLDivElement>(null);
  useGrowSmoothly(area);
  const orbButton = useRef<HTMLButtonElement>(null);
  const spin = useRef(new OrbSpin());
  // What the sphere projects above it while it works (ADR-0126), and where RunResult says it goes.
  const [projection] = useState(makeProjection);
  const [overhead, setOverhead] = useState<HTMLDivElement | null>(null);
  const theme = scheme === "light" ? "light" : "dark";
  const tint = useTint();
  const agent = useAgentReady();
  // What the sphere says of the request on screen goes there (RunResult).
  const [beside, setBeside] = useState<HTMLDivElement | null>(null);
  const startRun = useStartRun();
  const retryRun = useRetryRun();
  /** How many times a request that failed was taken up again from here. */
  const [tries, setTries] = useState(0);
  const cancelRun = useCancelRun();
  const steerRun = useSteerRun();
  const awaits = useUi((s) => s.awaits);
  const forgetPrivate = useDeletePrivate();
  // The exchange on screen, the one of the address; the next message continues its conversation.
  // One sent or picked here is known already; one opened by its address alone is asked for.
  const requestId = useUi((s) => s.home.request);
  const known = useUi((s) => s.request);
  const isKnown = known !== null && known.id === requestId;
  const asked = useRequest(me.data && !isKnown ? requestId : undefined);
  const run: ShownRequest | null = isKnown
    ? known
    : asked.data && asked.data.id === requestId
      ? {
          id: asked.data.id,
          question: asked.data.question ?? "",
          conversationId: asked.data.conversation_id,
          private: asked.data.private as Private | null | undefined,
        }
      : null;
  const setRun = useUi((s) => s.openRequest);
  // The cards of the requests (ADR-0094), and the topic of the one on screen.
  const wide = useMediaQuery("(min-width: 1240px)", true, { getInitialValueInEffect: false });
  const news = useLiveCards(!!me.data);
  const { data: topic, dataUpdatedAt: topicReadAt } = useTopic(run?.id);
  const card = run ? (topic?.context_id ?? topic?.requests[0]?.conversation_id ?? null) : null;
  // Opened by its card: what is written next goes on with its topic, until the person leaves it.
  const heldTopic = useUi((s) => s.heldTopic);
  const holdTopic = useUi((s) => s.holdTopic);
  const held = run && topic && heldTopic !== null && topic.context_id === heldTopic ? topic : null;
  const read = useSyncExternalStore(
    noopSubscribe,
    () => true,
    () => false,
  );
  const waitingForRun = !run && (read ? !!requestId && !asked.isError : !!opening);
  // A request that is not there (or not theirs): said, then the presence screen.
  useEffect(() => {
    if (!asked.error) return;
    notifications.show({
      message: errorMessage(asked.error, t),
      color: "red",
      closeButtonProps: { "aria-label": t("common.close") },
    });
    const { route, home, go } = useUi.getState();
    if (route === home) go(HOME, { replace: true });
    else useUi.setState({ home: HOME });
  }, [asked.error, t]);
  // Attachments go to Files first (progress 0..1), then ride with the message.
  const [uploading, setUploading] = useState<number | null>(null);
  const [running, setRunning] = useState(false);
  const onPhase = useCallback((terminal: boolean) => setRunning(!terminal), []);
  // On a phone the answer needs the screen: from its first words, the sphere is a small one beside the
  // buttons of the header, and what it says is on the same line.
  const phone = usePhone();
  const [reading, setReading] = useState(false);
  // How the home screen is arranged (ADR-0156): one answer at a time or the topic as a thread, and what is
  // side by side on a wide screen.
  const layout = useShownLayout();
  const [sphere] = useSphere();
  const requestsThere = useRequestsThere();
  const {
    threaded,
    apart,
    aside: split,
    listed,
  } = arrangement(layout, {
    wide,
    request: run !== null,
    menu: menuOpen,
  });
  // The room of each part, known before its content is: nothing jumps when that comes.
  const sideBySide =
    layout.split === "none" || !(run || waitingForRun) || (menuOpen && layout.split === "sphere")
      ? undefined
      : layout.split;
  const [cardsOpen] = useCardsOpen();
  const noCards = useCards().data?.length === 0;
  // The sphere where the arrangement has none: a small one.
  const small = !layout.sphere || layout.made?.sphere === "small";
  /** What the arrangement is made of (ADR-0259): home.css does the rest. */
  const made = settingsOf(layout);
  // Where the sphere speaks when that is not beside it, and where its steps go beside the answer.
  const [under, setUnder] = useState<HTMLDivElement | null>(null);
  const aside = sphere && phone && (reading || (threaded && run !== null)) && !menuOpen;
  // The sphere shows when an answer is being read aloud.
  const speaking = useSpeaking();
  useEffect(() => {
    const { presence, setPresence } = useUi.getState();
    if (speaking) setPresence("speaking");
    else if (presence === "speaking") setPresence("idle");
  }, [speaking]);

  const openInTopic = (r: Schemas["TopicRequest"], full = false) =>
    setRun({ id: r.run_id, question: r.question, conversationId: r.conversation_id }, full);
  // One answer per screen: a finger goes to the next one, as the arrows do.
  const swipe = useSwipe(phone && made.swipe === "yes" && run !== null, (way) => {
    const to = topic && run && topicWays(topic.requests, run.id)?.[way];
    if (to) openInTopic(to);
  });

  const notify = useNotify();
  const zone = useZoneQuestion();
  const fail = (e: unknown) => {
    if (e instanceof ApiError && e.blocked) return notify.error(e);
    notifications.show({
      message: errorMessage(e, t),
      color: "red",
      closeButtonProps: { "aria-label": t("common.close") },
    });
  };

  const qc = useQueryClient();
  const place = choicePlace(useCurrentWorkspace());

  /** Resolves to false when the message did not leave. */
  const send = async (
    text: string,
    files: OutgoingFile[],
    newTopic: boolean,
    /** Deep research, a budget and a time of its own (ADR-0098). */
    options: RequestOptions = NO_OPTIONS,
    /** Files already in Files: those of a request asked again. `edits`: the message it is asked instead of. */
    again: { ids: string[]; names: string[]; edits?: string } = { ids: [], names: [] },
    /** The first conversation: the assistant gets to know the person. */
    introduction = false,
  ): Promise<boolean> => {
    signalUniverse({ type: "sent" });
    const attachments = [...again.ids];
    if (files.some((f) => !f.sent)) {
      setUploading(0);
      try {
        for (const [i, { file, name, sent }] of files.entries()) {
          const id =
            sent ??
            (await uploadFile(file, { name, for_message: true }, (p) => setUploading((i + p) / files.length)))
              .id;
          attachments.push(id);
        }
      } catch (e) {
        fail(e);
        return false;
      } finally {
        setUploading(null);
      }
    } else attachments.push(...files.flatMap((f) => f.sent ?? []));
    let sent: (ok: boolean) => void = () => undefined;
    const left = new Promise<boolean>((resolve) => (sent = resolve));
    // A model chosen for this message only goes with it (ADR-0076); the open space's setting applies.
    const next = useUi.getState().nextModel;
    // Private: a conversation of its own, unless the one on screen is private in the same way already.
    const apart = !!again.edits || newTopic || (options.private !== null && options.private !== run?.private);
    startRun.mutate(
      {
        text,
        new_topic: newTopic,
        attachments,
        conversation_id: apart ? undefined : run?.conversationId,
        // What is on screen is a hint, not an order: a request about something else leaves it (ADR-0116).
        near_context_id: apart ? undefined : (held?.context_id ?? undefined),
        private: options.private ?? undefined,
        model: next ? { provider_id: next.provider_id, model: next.model } : undefined,
        workspace_id: place ?? undefined,
        research: options.research || undefined,
        thinking: options.thinking ?? undefined,
        urgent: options.urgent || undefined,
        check: options.check || undefined,
        budget_micros: options.budgetMicros ?? undefined,
        time_limit_min: options.minutes ?? undefined,
        introduction: introduction || undefined,
        // The composer showed all that went with the message: what was taken away stays away.
        ...(again.edits && { edits: again.edits, as_sent: true }),
      },
      {
        onSuccess: (created) => {
          if (next) useUi.getState().setNextModel(null);
          setRun({
            id: created.run.id,
            question: text,
            files: [...again.names, ...files.map((f) => f.label)],
            conversationId: created.run.conversation_id,
            private: created.run.private as Private | null | undefined,
            fresh: true,
            edits: again.edits,
          });
          setRunning(true);
          if (created.run.private) void qc.invalidateQueries({ queryKey: ["runs", "private"] });
          sent(true);
        },
        onError: (e) => {
          if (again.edits && e instanceof ApiError && e.code === "conflict") {
            saidHere(e);
            notify.warn(t("message.notYours"));
          } else fail(e);
          // A refused choice: what the server says now replaces what the composer showed.
          if (e instanceof ApiError && e.fields.some((f) => f.field === "model" || f.field === "kept_model"))
            void qc.invalidateQueries({ queryKey: modelChoiceKeys.all });
          sent(false);
        },
      },
    );
    return left;
  };

  /** Out of the private conversation on screen: what is written next is an ordinary request. */
  const leavePrivate = () => useUi.getState().go(HOME);
  const deletePrivate = async () => {
    if (!run) return;
    const sure = await confirmAction({
      message: t("private.deleteSure"),
      confirmLabel: t("private.deleteNow"),
      danger: true,
    });
    if (!sure) return;
    // Left first: nothing asks for a request that is gone.
    leavePrivate();
    forgetPrivate.mutate(run.conversationId, {
      onError: fail,
      onSuccess: () =>
        notifications.show({
          message: t("private.deleted"),
          color: "accent",
          closeButtonProps: { "aria-label": t("common.close") },
        }),
    });
  };

  /**
   * Takes up a request that failed where it stopped: the same one, nothing is said twice in its
   * conversation.
   */
  const retry = () => {
    if (!run) return;
    const chosen = useUi.getState().nextModel;
    retryRun.mutate(
      {
        id: run.id,
        model: chosen ? { provider_id: chosen.provider_id, model: chosen.model } : undefined,
        workspace_id: place ?? undefined,
      },
      {
        onSuccess: () => {
          if (chosen) useUi.getState().setNextModel(null);
          forgetOne(run.id);
          setTries((n) => n + 1);
          setRunning(true);
        },
        onError: (e) => {
          fail(e);
          if (e instanceof ApiError && e.fields.some((f) => f.field === "model" || f.field === "kept_model"))
            void qc.invalidateQueries({ queryKey: modelChoiceKeys.all });
        },
      },
    );
  };

  /**
   * Asks again what was answered already, with a model that sees its pictures or once a site is allowed: its
   * words as they were typed, with its files.
   */
  const askAgain = async () => {
    if (!run) return;
    // One sent from here without files is known whole; a recent one is cut, its files are not known.
    if (run.fresh && !run.files?.length) {
      await send(run.question, [], false);
      return;
    }
    try {
      const whole = await qc.fetchQuery(requestQuery(run.id));
      const files = stillThere(whole.files);
      const again = { ids: files.map((f) => f.id), names: files.map((f) => f.name) };
      await send(whole.question ?? run.question, [], false, NO_OPTIONS, again);
    } catch (e) {
      fail(e);
    }
  };

  // Route unauthenticated visitors to setup (fresh instance) or sign-in.
  useEffect(() => {
    if (me.error instanceof ApiError && me.error.status === 401 && setup.data) {
      const { pathname, search } = window.location;
      router.replace(setup.data.initialized ? signInPath(pathname + search) : "/setup");
    }
  }, [me.error, setup.data, router]);

  const appliedTheme = useRef<string | null>(null);
  // Apply the user's stored preferences (theme, language) and start the guide on first visit.
  useEffect(() => {
    const user = me.data?.user;
    if (!user) return;
    // Once per change, and only a change: applying a theme, even the one that is there, stops every
    // transition on the page.
    if (appliedTheme.current !== user.theme) {
      appliedTheme.current = user.theme;
      const scheme = user.theme === "system" ? "auto" : (user.theme as "light" | "dark");
      if (scheme !== colorScheme) setColorScheme(scheme);
    }
    if (user.locale !== locale) {
      setLocaleCookie(user.locale);
      router.refresh();
    }
    // First visit: the setup assistant, then the guide (started when the assistant closes).
    if (!user.onboarding_done && !offered.current) {
      offered.current = true;
      setOnboardingOpen(true);
    }
  }, [me.data, locale, router, colorScheme, setColorScheme, setOnboardingOpen]);

  // Back from single sign-on, which only knows the home page: to the address asked for before it.
  const signedIn = !!me.data;
  useEffect(() => {
    if (!signedIn || useUi.getState().route !== HOME) return;
    const next = takeNext();
    const route = next ? routeOf(next) : null;
    if (route) useUi.getState().go(route, { replace: true });
  }, [signedIn]);

  // Back from linking an account at the sign-in provider (the outcome is in the URL fragment).
  useEffect(() => {
    if (!me.data || me.data.user.locale !== locale) return; // told in their language, after a switch
    const outcome = takeFragment("oidc")?.get("oidc");
    if (!outcome) return;
    const linked = outcome === "linked";
    notifications.show({
      message: t(linked ? "sso.linked" : outcome === "taken" ? "sso.taken" : "sso.failed"),
      color: linked ? "accent" : "red",
      closeButtonProps: { "aria-label": t("common.close") },
    });
  }, [me.data, locale, t]);

  // Back from signing in at another service (email provider, MCP server, drive): `/account/<section>#oauth=…`.
  useEffect(() => {
    if (!me.data || me.data.user.locale !== locale) return; // told in their language, after a switch
    const params = takeFragment("oauth");
    const outcome = params?.get("oauth");
    if (!params || !outcome) return;
    const { route } = useUi.getState();
    const section = route.panel === "account" ? route.section : null;
    const connected = outcome === "connected";
    // Calendars, contacts and banks have words of their own for what the service answered.
    const own = `${section}.outcome.${outcome}`;
    const mine = (section === "calendars" || section === "contacts" || section === "bank") && t.has(own);
    const api = `apis.errors.${outcome}`;
    const said = `oauth.outcome.${outcome}`;
    const key = mine ? own : section === "apis" && !t.has(said) && t.has(api) ? api : said;
    notifications.show({
      message: connected ? t("oauth.outcome.connected") : t.has(key) ? t(key) : t("oauth.outcome.failed"),
      color: connected ? "accent" : "red",
      closeButtonProps: { "aria-label": t("common.close") },
    });
  }, [me.data, locale, t]);

  // Back from GitHub (ADR-0078): the app registered, or the person's connection, `#github=…`.
  useEffect(() => {
    if (!me.data || me.data.user.locale !== locale) return; // told in their language, after a switch
    const params = takeFragment("github");
    const outcome = params?.get("github");
    if (!params || !outcome) return;
    // Back from the page that sends the manifest, without going to GitHub: nothing happened.
    if (outcome === "back") return;
    const good = outcome === "created" || outcome === "connected" || outcome === "installed";
    const key = `github.outcome.${outcome}`;
    notifications.show({
      message: t.has(key) ? t(key) : t("github.outcome.unreachable"),
      color: good ? "accent" : "red",
      closeButtonProps: { "aria-label": t("common.close") },
    });
  }, [me.data, locale, t]);

  // Back from allowing a card issuer (ADR-0079): `#card-issuer=…`.
  useEffect(() => {
    if (!me.data) return;
    const outcome = new URLSearchParams(window.location.hash.slice(1)).get("card-issuer");
    if (!outcome) return;
    window.history.replaceState(null, "", window.location.pathname);
    const connected = outcome === "connected";
    const key = `vault.issuers.outcome.${outcome}`;
    notifications.show({
      message: t.has(key) ? t(key) : t("vault.issuers.outcome.failed"),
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

  const watching = useWake((s) => s.state === "watching");

  if (!me.data) {
    return (
      <main className="grid min-h-dvh place-items-center" aria-busy="true">
        <Loader color="accent" aria-label={t("common.loading")} />
      </main>
    );
  }

  const name = me.data.user.first_name;
  // Without a model it cannot answer: said at rest, in red, never over what it is doing.
  const unconfigured = !agent.ready && !agent.loading;
  const shown = shownPresence(presence, unconfigured, watching);
  const stateColor = colorOf(theme, sphereTargets[shown].state, tint);
  const role = me.data.role;
  const lends = can(role, "models");
  // Who may connect no model at all is told to ask for one.
  const connectModel =
    lends || can(role, "own_models") ? () => useUi.getState().connectModel(lends) : undefined;
  const topics = speechTopics({ unconfigured, waiting, presence, otherZone: zone !== null });
  const speech = topics.flatMap((topic): Speech[] => {
    if (topic.kind === "noModel")
      return [
        {
          id: topic.id,
          text: t(connectModel ? "presence.speech.noModel" : "presence.speech.noModelAsk"),
          tone: "danger",
          ...(connectModel && {
            action: { label: t("presence.speech.connect"), onClick: connectModel },
          }),
        },
      ];
    if (topic.kind === "approvals")
      return [
        {
          id: topic.id,
          text: t("presence.speech.approvals", { count: topic.count }),
          tone: "warn",
          action: { label: t("presence.speech.see"), onClick: () => setInboxOpen(true) },
          dismissible: true,
        },
      ];
    if (!zone) return [];
    const { device, account } = zone;
    return [
      {
        id: topic.id,
        text: t("settings.deviceZone.ask", { device, account }),
        tone: "accent",
        action: { label: t("settings.deviceZone.use", { place: device }), onClick: zone.follow },
        other: { label: t("settings.deviceZone.keep", { place: account }), onClick: zone.keep },
      },
    ];
  });

  const result = run && (
    <RunResult
      // Taken up again, it is followed from its start.
      key={`${run.id}:${tries}`}
      thread={threaded && !apart}
      runId={run.id}
      question={run.question}
      files={run.files ?? (run.fresh ? [] : undefined)}
      onPhase={onPhase}
      onReading={setReading}
      aside={aside}
      speak={run.fresh}
      beside={sphere ? beside : null}
      under={apart ? undefined : split || threaded ? under : undefined}
      low={!sphere || split || apart || small}
      overhead={sphere && !small && !apart ? overhead : null}
      flat={!sphere || small || apart}
      bare={!sphere || apart}
      projection={projection}
      discreet={!!run.private}
      onAsk={(text, given) => void send(text, [], false, { ...NO_OPTIONS, ...given })}
      onRetry={(failed) => (failed ? retry() : void askAgain())}
      asking={startRun.isPending || retryRun.isPending}
      topic={apart ? undefined : topic}
      onTopicRequest={openInTopic}
    />
  );

  // Its other side (ADR-0260): the pages, in place of the sphere and the message box. A panel opens over them as well.
  if (pages)
    return (
      <div className="home">
        <Header />
        <div aria-hidden="true" className="universe pointer-events-none fixed inset-0 z-0" />
        <PagesScreen open={pages === true ? null : pages} />
        <CardNews cards={news} />
        <WakeWatcher />
        <PanelHost />
        <ServerState />
        <LateWork />
        {onboardingOpen && <Onboarding />}
        <Guide />
      </div>
    );

  return (
    <div
      className="home"
      data-layout={layout.id}
      data-list={layout.list}
      data-folded={!cardsOpen || undefined}
      data-none={noCards || undefined}
      data-split={sideBySide}
      data-side={made.list === "right" ? "right" : undefined}
      {...(layout.made && {
        "data-width": made.width,
        "data-text": made.text,
        "data-density": made.density,
        "data-fit": made.fit,
        "data-box": run || waitingForRun || menuOpen ? undefined : made.box,
      })}
    >
      <Header />
      <SubscriptionReturn />
      {sphere ? (
        <Universe
          state={shown}
          theme={theme}
          mark={run?.private ?? null}
          orb={orbButton}
          spin={spin}
          projection={projection}
          calm={made.sky === "calm"}
        />
      ) : (
        <div aria-hidden="true" className="universe pointer-events-none fixed inset-0 z-0" />
      )}
      <main
        {...swipe}
        data-sky
        className={`relative isolate z-[1] flex flex-col items-center px-5 max-sm:px-4 low:px-[max(20px,var(--safe-side))] ${
          // A conversation fits the viewport exactly: the answer takes the room left and scrolls.
          // It sits on the composer (the composer's own top padding is a fade, hence the overlap):
          // centred, a short reply left a wide gap above the composer.
          run
            ? `h-dvh ${aside ? "justify-start" : "justify-end"} pb-[calc(var(--composer-height,150px)+var(--note-room,0px)-4px)] pt-[calc(var(--bar-top)+52px)] max-sm:pt-[calc(var(--bar-top)+48px)] low:pt-[calc(var(--bar-top)+48px)]`
            : "min-h-dvh justify-center pb-[calc(var(--composer-height,150px)+var(--note-room,0px)+10px)] pt-[calc(var(--bar-top)+56px)] max-sm:pt-[calc(var(--bar-top)+48px)]"
        }`}
      >
        <div
          ref={openArea}
          aria-hidden="true"
          className={`home-open pointer-events-none invisible absolute ${OPEN_SIZE}`}
        />
        <div ref={setOverhead} className="contents" />
        {sphere && (
          <div
            ref={area}
            data-sky
            className={`home-sphere grid aspect-square shrink-0 place-items-center [container-type:inline-size] ${
              aside ? "sphere-aside" : "relative"
            } ${
              // The open menu needs the full circle: the reply makes room for it.
              aside
                ? ""
                : small && !menuOpen
                  ? "w-[min(110px,14dvh)]"
                  : split
                    ? "w-[min(260px,30dvh)]"
                    : run && threaded && !menuOpen
                      ? "w-[min(150px,18dvh)]"
                      : run && !menuOpen
                        ? // What it does on the way (run/WorkLog.tsx), then its answer, are read first, but for what it asks: that
                          // card stands beside the sphere, and needs the room above it.
                          "w-[min(220px,40vw,26dvh)] [main:has(:is(.work-log-box,.answer-card)):not(:has(.speech-asks))_&]:w-[min(140px,17dvh)] max-sm:w-[min(150px,18dvh)] max-sm:[:has(>.hologram)+&]:w-[min(116px,14dvh)] sm:[@media(max-height:760px)]:[:has(>.hologram)+&]:w-[20dvh]"
                        : REST_SIZE
            }`}
          >
            <div className="relative z-[2] grid aspect-square w-[61%] place-items-center">
              <Orb ref={orbButton} spin={spin} state={shown} theme={theme} mark={run?.private ?? null} />
            </div>
            <SphereSpeech messages={speech} hidden={menuOpen || onboardingOpen || run !== null} />
            <div ref={setBeside} className="contents" />
            <RadialMenu areaSize={openSize} orbButton={orbButton} />
          </div>
        )}
        {/* At rest there is nothing to say; otherwise what it is doing, in the colour of the sphere.
            With a request on screen the sphere says it in its own words. It takes no room of its own: what is below
            stays where it is, and the page never scrolls for it. */}
        <div
          className={`flex shrink-0 items-center justify-center gap-2 text-xs text-muted ${shown === "idle" || run ? "sr-only" : "-mb-4"}`}
          role="status"
          aria-live="polite"
        >
          <span
            className="h-[7px] w-[7px] rounded-full"
            style={{ background: stateColor, boxShadow: `0 0 10px ${stateColor}` }}
          />
          <span>{t(`presence.state.${shown}`)}</span>
        </div>
        {run && (split || (threaded && !apart && sphere)) && <div ref={setUnder} className="home-under" />}
        {run ? (
          <InThread
            on={threaded}
            run={run}
            topic={topic}
            topicReadAt={topicReadAt}
            brief={apart}
            onOpen={(r, how) => {
              openInTopic(r, how === "answer");
              if (how === "details") useUi.getState().showDetails(true);
            }}
            onAsk={(text, given) => void send(text, [], false, { ...NO_OPTIONS, ...given })}
            asking={startRun.isPending}
          >
            {apart ? <Beside runId={run.id} question={run.question} busy={running} /> : result}
          </InThread>
        ) : waitingForRun ? null : (
          <>
            {/* Its background takes no room: the screen does not scroll for it. */}
            <h1
              data-sky
              // Its arrangement has no greeting: still the title of the page for who listens to it.
              data-hidden={made.greeting === "hidden" || undefined}
              className="home-greeting over-sky m-0 -mb-[5px] mt-[15px] text-center text-[clamp(25px,4vw,36px)] font-medium tracking-[-1.35px] low:-mt-[5px] low:text-[20px] low:tracking-[-0.5px]"
            >
              {name ? t("presence.greetingNamed", { name }) : t("presence.greeting")}
            </h1>
            {!sphere && <SphereSpeech inline messages={speech} hidden={onboardingOpen} />}
            {!requestId && <HomePins />}
            {!requestId && (
              <FirstWays
                ready={agent.ready}
                busy={startRun.isPending}
                onStart={() => void send(t("presence.startAsk"), [], true, NO_OPTIONS, undefined, true)}
              />
            )}
          </>
        )}
        {run && threaded && !apart && !sphere && <div ref={setUnder} className="home-under" />}
      </main>
      {apart && (
        <aside className="home-answer" aria-label={t("answer.title")} data-testid="home-answer">
          {result}
        </aside>
      )}
      {listed && <RequestRail current={card} />}
      <CardNews cards={news} />
      <Composer
        above={
          <div className="request-ways">
            {!listed && <RequestPill current={card} />}
            {run && !(listed && requestsThere) && <NewConversation />}
          </div>
        }
        onTopic={run !== null}
        secret={
          run?.private
            ? { how: run.private, onLeave: leavePrivate, onDelete: () => void deletePrivate() }
            : null
        }
        topic={
          held?.context_id ? { id: held.context_id, title: held.title, onLeave: () => holdTopic(null) } : null
        }
        canSend={can(role, "ask") && (agent.ready || agent.loading)}
        onUnavailable={can(role, "ask") ? connectModel : undefined}
        unavailable={can(role, "ask") ? undefined : t("composer.roleOff")}
        // A request left to go on by itself does not keep the next one from leaving.
        busy={(run !== null && running) || startRun.isPending || uploading !== null}
        locale={locale}
        attachments
        uploading={uploading}
        onSend={(text, files, newTopic, options, edits) =>
          send(text, files, newTopic, options, edits ? { ids: [], names: [], edits } : undefined)
        }
        onOpenRecent={(r) => {
          holdTopic(null);
          setRun({ id: r.run_id, question: r.question, conversationId: r.conversation_id });
        }}
        onStop={() =>
          run &&
          cancelRun.mutate(run.id, {
            onError: (e) =>
              notifications.show({
                message: errorMessage(e, t),
                color: "red",
                closeButtonProps: { "aria-label": t("common.close") },
              }),
          })
        }
        stopping={running && run !== null && cancelRun.variables === run.id && !cancelRun.isError}
        awaited={run !== null && awaits === run.id}
        onSteer={(text) =>
          run &&
          steerRun.mutate(
            { id: run.id, text },
            {
              onSuccess: () =>
                notifications.show({
                  message: t(awaits === run.id ? "run.saidInstead" : "run.steered"),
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
      <WakeWatcher />
      <PointerLight color={stateColor} />
      <PanelHost />
      {interpreting && <Interpreter />}
      {talking && <TalkWindow />}
      <ServerState />
      <LateWork />
      {onboardingOpen && <Onboarding />}
      <Guide />
    </div>
  );
}
