/**
 * Home: the sphere, what Bragnan knows around it, and what it is doing above it (src/presence).
 * Type or talk, with files and what the request is given, follow the answer as it streams, see the
 * actions it takes and answer its approvals; answers are read aloud when the person chose so, and
 * always in a conversation by voice. Several requests go on at once: their cards (ADR-0094) bring each
 * one back here. The person chooses how it is arranged (ADR-0156): with the sphere, as in a messaging app, or one
 * answer per screen.
 */
import { useCallback, useEffect, useEffectEvent, useRef, useState, type ComponentRef } from "react";
import {
  Alert,
  Animated,
  Easing,
  I18nManager,
  Keyboard,
  ScrollView,
  StyleSheet,
  useColorScheme,
  useWindowDimensions,
  View,
} from "react-native";
import { useLocalSearchParams, useRouter } from "expo-router";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useLocale, useTranslations } from "use-intl";
import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import {
  applyEvent,
  approvalBatches,
  emptyRun,
  follow,
  isTerminal,
  presenceOf,
  spokenText,
  type RunView,
} from "@bragnan/client";
import { screensOf } from "@bragnan/client/screens";
import { addFiles, addText, pastedBetween, stillThere, withReferences } from "@bragnan/client/draft";
import type { NextModel } from "@bragnan/client/modelChoice";
import { NO_OPTIONS, type RequestOptions } from "@bragnan/client/requestLimits";
import { stagesOf } from "@bragnan/client/stages";
import { subjectOf } from "@bragnan/client/tools";
import { spokenCode } from "@bragnan/client/views";
import { GlInk } from "@bragnan/presence/glInk";
import { OrbSpin } from "@bragnan/presence/orbSpin";
import { Projection } from "@bragnan/presence/projection";
import type { PresenceState } from "@bragnan/presence/states";
import { signalUniverse } from "@bragnan/presence/universe";
import { forget, takePicture, textFile } from "@/attach";
import { useStart } from "@/glance/useStart";
import { useIncoming } from "@/incoming";
import { useDeleted } from "@/deleted";
import { useCards, useInboxCount, useInFront, type Opened, useSeen } from "@/board";
import { useLayout } from "@/layout";
import { useChoices } from "@/phone";
import { LivePreview } from "@/presence/LivePreview";
import { Morning } from "@/presence/Morning";
import { Orb } from "@/presence/Orb";
import { ASIDE, isTight, placesOf } from "@/presence/place";
import { Sky } from "@/presence/Sky";
import { useStill } from "@/presence/still";
import { useProjected } from "@/presence/useProjected";
import { say, stopSpeaking, useSpeaking } from "@/speaker";
import { useApi, useApp } from "@/state";
import { AnswerCard, AnswerHead } from "@/ui/AnswerCard";
import type { Again } from "@/ui/run/MessageMenu";
import { ApprovalCard } from "@/ui/ApprovalCard";
import { ApiProposal } from "@/ui/ApiProposal";
import { McpProposal } from "@/ui/McpProposal";
import { Proposal } from "@/ui/Proposal";
import { ServerScreen } from "@/ui/ServerScreen";

import { PicturesNote, RunFailed } from "@/ui/ModelTrouble";
import { SitesRefused } from "@/ui/SitesRefused";
import { useAccepting } from "@/accepting";
import { useHurrying } from "@/hurrying";
import { Composer, type OtherWay } from "@/ui/composer/Composer";
import { LimitsForm } from "@/ui/composer/LimitsForm";
import { HabitProposalCard, useHabits } from "@/ui/HabitProposals";
import type { Pane } from "@/ui/composer/More";
import {
  asBefore,
  edited,
  emptyMessage,
  unchanged,
  uploadAll,
  type Edited,
  type Message,
  useFeature,
  useUsual,
  useWritten,
} from "@/ui/composer/message";
import { DemoRequests, LEAVE_HEIGHT, LeaveDemo } from "@/ui/Demo";
import { useFailure } from "@/ui/failure";
import { goGuide, places as guided } from "@/ui/guideSteps";
import { Helpers } from "@/ui/Helpers";
import { PrivateChip, type Private } from "@/ui/PrivateTalk";
import { TopicNote } from "@/ui/TopicNote";
import { AboveKeyboard, Button, IconButton, Note, Notice } from "@/ui/kit";
import { PageArrows } from "@/ui/PageArrows";
import { usePages } from "@/ui/usePages";
import { RequestPill, TopicChip } from "@/ui/RequestCards";
import { RunDone, RunHeld, RunNow } from "@/ui/run/RunNow";
import { Sent } from "@/ui/pictures";
import { Asked } from "@/ui/run/Bubble";
import { LateNote } from "@/ui/run/Marks";
import { RunSteps } from "@/ui/run/RunSteps";
import { Checked } from "@/ui/run/Checked";
import { WorkLog } from "@/ui/run/WorkLog";
import { Sheet } from "@/ui/Sheet";
import { Bone, Waiting } from "@/ui/Skeleton";
import { overSky, useTheme } from "@/ui/theme";
import { useVoiceChoices, VoiceFirst } from "@/ui/VoiceFirst";
import { useToolName } from "@/ui/toolName";
import { useVoice } from "@/voice";
import { Text, TextInput } from "@/ui/Text";
import { usePagesHere } from "@/pages";
import { WakeChip } from "@/ui/wake/WakeChip";
import { setWake, useWake } from "@/wake";

/** What is said beside the small sphere, on two lines at most (`Said`). */
const ASIDE_LINE = 40;

interface Turn {
  runId: string;
  text: string;
  /** The names of what went with it; unknown for a request opened later. */
  files?: string[];
  view: RunView;
  /** Those of a topic may come from several conversations. */
  conversation: string;
  /** What is done in it was accepted beforehand when it was sent from here (ADR-0283). */
  acceptAll?: boolean;
  /** It was over before it was opened, and what it did is still on its way. */
  loading?: boolean;
  /** The request of each version of its message, when it was asked in several wordings (ADR-0199). */
  versions?: readonly string[];
}

/** What a request uses of what is known lights up around the sphere, and what it teaches joins it. */
function tellUniverse(event: string, data: string) {
  if (event !== "context.routed" && event !== "memory.used" && event !== "run.status") return;
  let p: { created?: boolean; context_id?: string; nodes?: string[]; status?: string };
  try {
    p = (JSON.parse(data) as { payload?: typeof p }).payload ?? {};
  } catch {
    return;
  }
  if (event === "run.status") {
    if (p.status && isTerminal(p.status as RunView["phase"])) signalUniverse({ type: "learnt" });
  } else if (p.created) signalUniverse({ type: "learnt" });
  else if (p.context_id) signalUniverse({ type: "recalled", ids: [p.context_id] });
  else if (p.nodes?.length) signalUniverse({ type: "recalled", ids: p.nodes });
}

/** Only these words, whatever was being written. */
const asking = (text: string, options: RequestOptions = NO_OPTIONS): Message => ({
  ...emptyMessage,
  text,
  options,
});

/** The files of a request asked again: they are not sent a second time. */
interface Kept {
  ids: readonly string[];
  names: readonly string[];
}
const NOTHING_KEPT: Kept = { ids: [], names: [] };

/** Requests of a topic shown when its card is opened. Where they are read one after the other, going up reads as many
 *  more; the others are in the web app. */
const SHOWN = 10;
/** Closer than this to the first one, the earlier ones are read (points). */
const SOON = 240;
/** A request in the conversation: what was asked, the head of its answer, the answer, and its end. */
const PARTS = 4;
/** What stays free under the last answer. */
const BELOW = 14;

export default function Chat() {
  const t = useTranslations("chat");
  const tc = useTranslations("common");
  const tp = useTranslations("shared.presence");
  const ts = useTranslations("shared");
  const tn = useTranslations("cards");
  const toolName = useToolName();
  const router = useRouter();
  const theme = useTheme();
  const light = useColorScheme() !== "dark";
  const locale = useLocale();
  const api = useApi();
  const { session, instance, streaming, demo } = useApp();
  const { layout, made, sphere, preview } = useLayout();
  const threaded = layout.flow === "thread";
  /** One answer per screen: the others are a swipe away. */
  const paged = layout.flow === "one" && made.swipe === "yes";
  const [turns, setTurns] = useState<Turn[]>([]);
  /** The one on screen where there is one per screen; null: the last. */
  const [page, setPage] = useState<string | null>(null);
  /** There are requests before the first of these. */
  const [earlier, setEarlier] = useState<"none" | "more" | "reading" | "failed">("none");
  const usual = useUsual();
  const [message, setMessage] = useWritten(usual);
  const mayAccept = useFeature("accept_all");
  const [pane, setPane] = useState<Pane | null>(null);
  const [uploading, setUploading] = useState<number | null>(null);
  const [conversation, setConversation] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  /** The request asked to stop, which ends in a moment. */
  const [stopping, setStopping] = useState<string | null>(null);
  /** Something that went well, until the next message. */
  const [told, setTold] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const scroll = useRef<ComponentRef<typeof ScrollView>>(null);
  /** Where the last question starts; it stays at the top, its answer written under it, until the
   *  person goes elsewhere in the conversation. */
  const question = useRef({ y: 0, held: false });
  /** The height the conversation is seen in: the last question has room to come to the top. */
  const [seenIn, setSeenIn] = useState(0);
  /** The height of that question, over its answer. */
  const [askedIn, setAskedIn] = useState(0);
  /** Where each question on screen is: one that becomes the last does not move, and is not measured again. */
  const placed = useRef(new Map<string, { y: number; height: number }>());
  const land = () => {
    if (question.current.held) scroll.current?.scrollTo({ y: question.current.y, animated: false });
  };
  /** Where the answer of the last request starts, and in it what waits for the person; whether the screen went there. */
  const asks = useRef({ answer: 0, card: 0, there: false });
  /** Brings what waits for the person under their eyes: the steps of a request leave it below the screen. */
  const goToAsks = () => {
    question.current.held = false;
    asks.current.there = true;
    scroll.current?.scrollTo({
      y: Math.max(0, asks.current.answer + asks.current.card - 12),
      animated: true,
    });
  };
  const input = useRef<ComponentRef<typeof TextInput>>(null);
  // What another app shares joins what is being written: the person sends it, or not.
  useIncoming(
    ({ text, files }) =>
      setMessage((m) => {
        const long = pastedBetween("", text);
        const label = (n: number) => ts("composer.attachments.pastedText", { n });
        const draft = addFiles(m.draft, files, null);
        return {
          ...m,
          text: long ? m.text : [m.text.trimEnd(), text].filter(Boolean).join("\n"),
          draft: long ? addText(draft, long.text, label, textFile) : draft,
        };
      }),
    () => setError(t("sharedFailed")),
  );
  const spin = useRef(new OrbSpin());
  // What the sphere projects while it works (ADR-0126), and what that is drawn with.
  const [ink] = useState(() => new GlInk());
  const [projection] = useState(() => new Projection(ink));
  // Once the room it was given is there.
  useEffect(land, [seenIn]);
  const follows = useRef(new Map<string, AbortController>());
  /** The topic whose card was opened: the next message goes on with it. */
  const [held, setHeld] = useState<{ id: string; title: string } | null>(null);
  /** What is written goes to a private conversation (ADR-0118). */
  const [secret, setSecret] = useState<Private | null>(null);
  const qc = useQueryClient();
  const inFront = useInFront();
  const cards = useCards();
  /** Answers already said to be read. */
  const seen = useRef(new Set<string>());
  /** Counts what was opened: a card that answers late does not replace the one opened after it. */
  const opened = useRef(0);

  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  /** An earlier message can be asked again in other words, unless an administrator turned it off. */
  const canEdit = me.data?.features?.includes("edit_messages") ?? false;
  const canCompare = me.data?.features?.includes("compare_models") ?? false;
  const settings = useVoiceChoices();
  const mode = settings.data?.mode ?? "system";
  // Someone who never asked anything is offered a way to begin.
  const topics = useQuery({
    queryKey: ["topics", "any", instance?.id],
    enabled: turns.length === 0 && !demo,
    queryFn: () => unwrap(api.GET("/api/v1/runs/topics", { params: { query: { limit: 1 } } })),
  });
  const lost = !demo && topics.data?.total === 0;
  // Coming from another assistant: offered until something was brought.
  const writes = me.data?.role?.capabilities.includes("write") ?? false;
  const imports = useQuery({
    queryKey: ["imports", instance?.id],
    enabled: lost && writes,
    queryFn: () => unwrap(api.GET("/api/v1/imports")),
  });
  const comes = lost && writes && imports.data?.length === 0;

  useEffect(() => {
    const all = follows.current;
    return () => all.forEach((c) => c.abort());
  }, []);

  /** A conversation by voice: what is said is sent, the answer is read, and it listens again. */
  const handsFree = useRef(false);
  const readAloud = useRef(async (_text: string): Promise<void> => undefined);

  const followRun = useCallback(
    (runId: string, over = false) => {
      if (!session) return;
      const ctl = new AbortController();
      follows.current.set(runId, ctl);
      let view = emptyRun;
      void follow(
        `${session.instance.url}/api/v1/runs/${runId}/events/stream`,
        async () => ({ authorization: `Bearer ${await session.accessToken()}` }),
        (e) => {
          view = applyEvent(view, e.event, e.data);
          tellUniverse(e.event, e.data);
          // What is over is shown as it ended, not lived again.
          if (over && !isTerminal(view.phase)) return;
          const next = view;
          setTurns((ts) => ts.map((x) => (x.runId === runId ? { ...x, view: next, loading: false } : x)));
        },
        {
          f: streaming,
          signal: ctl.signal,
          stop: () => isTerminal(view.phase),
        },
      ).finally(() => {
        // The same request may have been opened again meanwhile.
        if (follows.current.get(runId) === ctl) follows.current.delete(runId);
        if (over || ctl.signal.aborted) return;
        if (view.phase === "succeeded" && view.text) void readAloud.current(view.text);
        else handsFree.current = false;
      });
    },
    [session, streaming],
  );

  const over = turns
    .filter((x) => isTerminal(x.view.phase))
    .map((x) => x.runId)
    .join();
  useEffect(() => {
    if (!inFront || !over) return;
    const fresh = over.split(",").filter((id) => !seen.current.has(id));
    if (fresh.length === 0) return;
    fresh.forEach((id) => seen.current.add(id));
    void Promise.all(
      fresh.map((id) =>
        unwrap(api.POST("/api/v1/runs/{id}/seen", { params: { path: { id } } })).catch(
          // Not said (offline): the next time it is in front says it.
          () => seen.current.delete(id),
        ),
      ),
    ).then(() => qc.invalidateQueries({ queryKey: ["board"] }));
  }, [api, qc, inFront, over]);

  /** A failure in words: a refusal says why in their language. */
  const failure = useFailure();
  const said = (e: unknown) => failure(e, e instanceof Error ? e.message : String(e));

  /** Leaves what is on screen, which goes on by itself, for something else. */
  const leave = () => {
    opened.current++;
    follows.current.forEach((c) => c.abort());
    follows.current.clear();
    setConversation(null);
    setHeld(null);
    setSecret(null);
    setTurns([]);
    setPage(null);
    setEarlier("none");
    setError(null);
    // The message that was being changed is not here any more.
    setMessage(asBefore);
  };

  /** A request of a topic, to be read as it ended or followed as it goes on. */
  const turnOf = (r: Schemas["TopicRequest"]): Turn => {
    const phase = r.status as RunView["phase"];
    const loading = isTerminal(phase);
    return {
      runId: r.run_id,
      text: r.question,
      view: loading ? { ...emptyRun, phase } : emptyRun,
      conversation: r.conversation_id,
      loading,
      versions: r.versions,
    };
  };

  /** A request was deleted, here or on the screen of its answer: the others stay, and what is asked next goes on from
   *  the last of them. */
  useDeleted((runId) => {
    const left = turns.filter((x) => x.runId !== runId);
    if (left.length === turns.length) return;
    const end = left.at(-1);
    if (!end) return leave();
    follows.current.get(runId)?.abort();
    setMessage((m) => (m.edits?.id === runId ? asBefore(m) : m));
    setTurns((ts) => ts.filter((x) => x.runId !== runId));
    setPage((p) => (p === runId ? null : p));
    setConversation(end.conversation);
    placed.current.delete(runId);
    // The last one is gone: the one before takes its place at the top.
    const before = turns.at(-1)?.runId === runId && placed.current.get(end.runId);
    if (before) {
      question.current = { y: before.y, held: true };
      setAskedIn(before.height);
    }
  });

  /** Shows a topic at this request, or in the version it is in. */
  const showTopic = async (runId: string) => {
    const mine = opened.current;
    const topic = await unwrap(api.GET("/api/v1/runs/{id}/topic", { params: { path: { id: runId } } }));
    if (opened.current !== mine) return;
    const shown = topic.requests.slice(-SHOWN);
    question.current = { y: 0, held: true };
    const past = shown.map(turnOf);
    setEarlier(topic.more || shown.length < topic.requests.length ? "more" : "none");
    setTurns(past);
    for (const turn of past) followRun(turn.runId, turn.loading);
  };

  const [changing, setChanging] = useState(false);
  /** Goes to another version of a message: what follows is what was asked in it. */
  const goToVersion = async (id: string) => {
    setChanging(true);
    try {
      await unwrap(api.POST("/api/v1/runs/{id}/version", { params: { path: { id } } }));
      follows.current.forEach((c) => c.abort());
      follows.current.clear();
      opened.current++;
      setPage(paged ? id : null);
      await showTopic(id);
    } catch (e) {
      setError(said(e));
    } finally {
      setChanging(false);
    }
  };

  /** Puts a message back where messages are written, with its files and what it was given (ADR-0199). */
  const change = async (turn: Turn) => {
    setError(null);
    setTold(null);
    try {
      const run = await unwrap(api.GET("/api/v1/runs/{id}", { params: { path: { id: turn.runId } } }));
      setMessage((m) => edited(run, m));
      input.current?.focus();
    } catch (e) {
      Alert.alert(ts("message.edit"), said(e));
    }
  };

  /** Shows another version of a message in the place of the one it comes from, and of what followed it. */
  const inPlaceOf = (id: string, instead: Turn) => {
    signalUniverse({ type: "sent" });
    setConversation(instead.conversation);
    setPage(null);
    setTurns((ts) => {
      const at = ts.findIndex((x) => x.runId === id);
      const kept = at < 0 ? ts : ts.slice(0, at);
      for (const x of ts.slice(kept.length)) follows.current.get(x.runId)?.abort();
      return [...kept, instead];
    });
    followRun(instead.runId);
    question.current.held = true;
  };

  /** Asks a message again as it was changed: it takes the place of the first one, and of what followed it. */
  const askInstead = async (m: Message, { id, before }: Edited) => {
    if (!session) return;
    const turn = turns.find((x) => x.runId === id);
    const text = m.text.trim();
    const { items } = m.draft;
    setSending(true);
    try {
      const attachments = await uploadAll(session, m.draft, setUploading);
      const { run } = await unwrap(
        api.POST("/api/v1/runs", {
          body: {
            ...bodyOf(m, attachments),
            accept_all: mayAccept ? m.options.acceptAll : undefined,
            edits: id,
            as_sent: true,
          },
        }),
      );
      setMessage(before);
      forget(items.map((i) => i.file));
      inPlaceOf(id, {
        runId: run.id,
        text,
        files: items.map((i) => i.label),
        view: emptyRun,
        conversation: run.conversation_id,
        versions: [...(turn?.versions?.length ? turn.versions : [id]), run.id],
      });
    } catch (e) {
      handsFree.current = false;
      setError(e instanceof ApiError && e.code === "conflict" ? ts("message.notYours") : said(e));
    } finally {
      setSending(false);
    }
  };

  const openCard = async (card: Opened) => {
    leave();
    const mine = opened.current;
    setConversation(card.conversation_id);
    // It goes on as it began: private.
    setSecret((card.private?.how as Private | undefined) ?? null);
    setHeld(card.context_id ? { id: card.context_id, title: card.title } : null);
    try {
      await showTopic(card.run_id);
    } catch (e) {
      if (opened.current === mine) setError(said(e));
    }
  };

  /** Another screen opens a request here: `/chat?request=…`. */
  const { request: asked, write } = useLocalSearchParams<{ request?: string; write?: string }>();
  const openAsked = useEffectEvent(async (id: string) => {
    // Once: coming back to this screen later shows what was left on it.
    router.setParams({ request: undefined });
    try {
      const run = await unwrap(api.GET("/api/v1/runs/{id}", { params: { path: { id } } }));
      await openCard({ run_id: id, conversation_id: run.conversation_id, context_id: null, title: "" });
      setSecret((run.private as Private | null | undefined) ?? null);
    } catch (e) {
      setError(said(e));
    }
  });
  useEffect(() => {
    if (asked) void openAsked(asked);
  }, [asked]);

  /** Another screen prepared a request: `/chat?write=…`. It begins a conversation, once the person sends it. */
  const prepare = useEffectEvent((words: string) => {
    router.setParams({ write: undefined });
    leave();
    setMessage((m) => ({ ...m, text: [m.text.trimEnd(), words].filter(Boolean).join("\n") }));
    input.current?.focus();
  });
  useEffect(() => {
    if (write) prepare(write);
  }, [write]);

  /** Reads the requests before the first one here; one page further back, that is the one shown. */
  const readEarlier = async (show = false) => {
    const first = turns[0];
    if (!first || earlier === "none" || earlier === "reading") return;
    const mine = opened.current;
    setEarlier("reading");
    try {
      const before = await unwrap(
        api.GET("/api/v1/runs/{id}/topic", {
          params: { path: { id: first.runId }, query: { before: first.runId } },
        }),
      );
      if (opened.current !== mine) return;
      const past = before.requests.slice(-SHOWN).map(turnOf);
      setTurns((ts) => [...past, ...ts]);
      setEarlier(before.more || past.length < before.requests.length ? "more" : "none");
      if (show) setPage(past.at(-1)?.runId ?? null);
      for (const turn of past) followRun(turn.runId, turn.loading);
    } catch {
      // Said where they would be, with a button: it does not ask again by itself.
      if (opened.current === mine) setEarlier("failed");
    }
  };

  const last = turns[turns.length - 1];
  /** The first thing that waits for the person in it. */
  const waitsFor = last?.view.approvals.find((a) => a.status === "pending")?.id;
  // It comes into sight by itself, unless they went to read something else.
  useEffect(() => {
    if (!waitsFor && asks.current.there) {
      // Answered: the question comes back to the top, and the answer is read from its first word.
      asks.current.there = false;
      question.current.held = true;
      land();
    }
    if (!waitsFor || !question.current.held) return;
    const soon = setTimeout(goToAsks, 350);
    return () => clearTimeout(soon);
  }, [waitsFor]);
  /** What is read: the last one, unless they went back to another. */
  const front = (paged && turns.find((x) => x.runId === page)) || last;
  const at = front ? turns.indexOf(front) : 0;
  const goTo = (way: "previous" | "next") => {
    const to = turns[at + (way === "next" ? 1 : -1)];
    if (to) {
      question.current = { y: 0, held: true };
      setPage(to.runId);
    } else if (way === "previous") void readEarlier(true);
  };
  const pages = usePages(paged && turns.length > 0, goTo);
  const busy = !!last && !isTerminal(last.view.phase);
  // It stopped: launched again, the same request is not stopping any more.
  if (stopping && !busy) setStopping(null);
  const accepting = useAccepting(
    last ? { id: last.runId, said: last.view.acceptAll, sent: last.acceptAll } : null,
  );
  const hurrying = useHurrying(last ? { id: last.runId, view: last.view } : null);
  /** It waits for the person: what they write answers it, and what waits is not done (ADR-0241). */
  const awaited = busy && !!waitsFor;

  /** Adds an instruction to the request on screen, which goes on. */
  const steer = async (text: string) => {
    if (!last) return;
    try {
      await unwrap(
        api.POST("/api/v1/runs/{id}/steer", { params: { path: { id: last.runId } }, body: { text } }),
      );
      setMessage((m) => ({ ...m, text: "" }));
      setTold(ts(awaited ? "saidInstead" : "steered"));
    } catch (e) {
      setError(said(e));
    }
  };

  /** A message as the instance gets it, wherever it goes. */
  const bodyOf = ({ text, draft, model, options }: Message, attachments: string[]) => ({
    text: withReferences(text.trim(), draft.items, (name) => ts("composer.attachments.see", { name })),
    attachments,
    model: model ? { provider_id: model.provider_id, model: model.model } : undefined,
    research: options.research || undefined,
    thinking: options.thinking ?? undefined,
    urgent: options.urgent || undefined,
    check: options.check || undefined,
    fast: options.fast || undefined,
    goal: options.goal || undefined,
    budget_micros: options.budgetMicros ?? undefined,
    time_limit_min: options.minutes ?? undefined,
  });

  /** Sends what is written with all that goes with it, or an answer picked in a card (`apart`).
   *  `introduction`: the first conversation, where the assistant gets to know the person. `kept`: files the
   *  instance has already. */
  const send = async (
    m: Message,
    apart = false,
    introduction = false,
    kept: Kept = NOTHING_KEPT,
    alone?: { how: Private | null },
  ) => {
    const text = m.text.trim();
    const { items } = m.draft;
    if (!session || sending) return;
    setError(null);
    setTold(null);
    // The room it took is for the sphere, its hologram and the answer.
    Keyboard.dismiss();
    if (m.edits) return unchanged(m) ? undefined : askInstead(m, m.edits);
    if (busy && !alone) return text ? steer(text) : undefined;
    if (!text && items.length === 0 && kept.ids.length === 0) return;
    setSending(true);
    signalUniverse({ type: "sent" });
    try {
      const attachments = [...kept.ids, ...(await uploadAll(session, m.draft, setUploading))];
      const created = await unwrap(
        api.POST("/api/v1/runs", {
          body: {
            ...bodyOf(m, attachments),
            conversation_id: alone ? undefined : (conversation ?? undefined),
            near_context_id: alone ? undefined : held?.id,
            private: (alone ? alone.how : secret) ?? undefined,
            // A new conversation starts as the message box showed; one that goes on is as it was left.
            accept_all: mayAccept && (alone || !conversation) ? m.options.acceptAll : undefined,
            introduction: introduction || undefined,
          },
        }),
      );
      setConversation(created.run.conversation_id);
      if (!apart) setMessage(emptyMessage);
      forget(items.map((i) => i.file));
      const files = [...kept.names, ...items.map((i) => i.label)];
      const turn = {
        runId: created.run.id,
        text,
        files,
        view: emptyRun,
        conversation: created.run.conversation_id,
        acceptAll: created.run.accept_all === true,
      };
      setPage(null);
      setTurns((ts) => (threaded || paged ? [...ts, turn] : [...ts, turn].slice(-30)));
      followRun(created.run.id);
      question.current.held = true;
    } catch (e) {
      handsFree.current = false;
      setError(said(e));
    } finally {
      setSending(false);
    }
  };

  /** Out of the conversation on screen, as a topic of its own or privately: with what is written, or before it is
   *  (`begin`: a command was written, not a message). */
  const sendAlone = (way: OtherWay, begin = false) => {
    const how = way === "apart" ? null : way;
    leave();
    setSecret(how);
    if (!begin && (message.text.trim() || message.draft.items.length > 0))
      void send(message, false, false, NOTHING_KEPT, { how });
  };

  /** Other models answer it too: one press away from it. */
  const compared = ({ runId }: Turn, ids: string[]) =>
    setTurns((ts) =>
      ts.map((x) =>
        x.runId === runId
          ? { ...x, versions: [...(x.versions?.length ? x.versions : [x.runId]), ...ids] }
          : x,
      ),
    );

  /** Asks the same again from the beginning, with its files, to this model if there is one: its message is there once, with
   *  another answer beside the first one. Where messages have no versions, it is sent once more. */
  const askAgain = async ({ runId, text, files, versions }: Turn, model: NextModel | null) => {
    setError(null);
    setSending(true);
    const chosen = model ? { provider_id: model.provider_id, model: model.model } : undefined;
    try {
      const whole = await unwrap(api.GET("/api/v1/runs/{id}", { params: { path: { id: runId } } }));
      if (canEdit) {
        const params = { path: { id: runId } };
        const run = await unwrap(
          api.POST("/api/v1/runs/{id}/retry", { params, body: { anew: true, model: chosen } }),
        ).catch(async (e: unknown) => {
          // An instance older than this app does not know how to begin again by itself.
          if (!(e instanceof ApiError && [404, 405, 409].includes(e.status) && !e.fields.length)) throw e;
          const body = { text: whole.question ?? text, edits: runId, model: chosen };
          return (await unwrap(api.POST("/api/v1/runs", { body }))).run;
        });
        inPlaceOf(runId, {
          runId: run.id,
          text,
          files,
          view: emptyRun,
          conversation: run.conversation_id,
          // That older instance may have taken up the same one.
          versions: run.id === runId ? versions : [...(versions?.length ? versions : [runId]), run.id],
        });
        return;
      }
      const there = stillThere(whole.files);
      const kept = { ids: there.map((f) => f.id), names: there.map((f) => f.name) };
      await send({ ...asking(whole.question ?? text), model }, true, false, kept);
    } catch (e) {
      setError(said(e));
    } finally {
      setSending(false);
    }
  };

  /** Takes up a request that failed or was stopped: the same one, with what it had found, and nothing is said twice. */
  const retry = async (turn: Turn, model: NextModel | null) => {
    const { runId } = turn;
    setError(null);
    setSending(true);
    try {
      await unwrap(
        api.POST("/api/v1/runs/{id}/retry", {
          params: { path: { id: runId } },
          body: { model: model ? { provider_id: model.provider_id, model: model.model } : undefined },
        }),
      );
      follows.current.get(runId)?.abort();
      seen.current.delete(runId);
      setTurns((ts) => ts.map((x) => (x.runId === runId ? { ...x, view: emptyRun, loading: false } : x)));
      followRun(runId);
    } catch (e) {
      // An instance older than this app only knows how to be asked again, or only takes up one that failed.
      const older = turn.view.phase === "cancelled" ? [404, 405, 409] : [404, 405];
      if (e instanceof ApiError && older.includes(e.status)) void askAgain(turn, model);
      else setError(said(e));
    } finally {
      setSending(false);
    }
  };

  /** Launches a request again: from the beginning, or from where it failed or was stopped. */
  const launchAgain = (turn: Turn, model: NextModel | null) =>
    void (turn.view.phase === "succeeded" ? askAgain(turn, model) : retry(turn, model));
  const againOf = (turn: Turn): Again | undefined =>
    isTerminal(turn.view.phase) && !turn.loading && !busy && !sending
      ? {
          goesOn: turn.view.phase !== "succeeded",
          anew: canEdit && !turn.view.handedBy,
          launch: (anew) => void (anew ? askAgain(turn, message.model) : retry(turn, message.model)),
        }
      : undefined;

  const stop = (runId: string) => {
    setStopping(runId);
    handsFree.current = false;
    void unwrap(api.POST("/api/v1/runs/{id}/cancel", { params: { path: { id: runId } } })).catch((e) => {
      setStopping(null);
      setError(said(e));
    });
  };

  /** What was said: sent at once in a conversation, otherwise left to read over. */
  const heard = (words: string | null) => {
    if (!words) {
      handsFree.current = false;
      return;
    }
    const whole = { ...message, text: [message.text.trimEnd(), words].filter(Boolean).join(" ") };
    setMessage(whole);
    if (handsFree.current) void send(whole);
  };
  const voice = useVoice(mode, settings.data?.system_told ?? false, session, heard, me.data?.user.id);
  const speaking = useSpeaking();
  /** It began with the phrase: one request and its answer, then this phone listens for the phrase again. */
  const once = useRef(false);
  const talk = (conversation: boolean, byPhrase = false) => {
    handsFree.current = conversation;
    once.current = byPhrase;
    Keyboard.dismiss();
    voice.start({ pauses: conversation });
  };
  useEffect(() => {
    readAloud.current = async (text) => {
      const s = settings.data;
      if (!s || !session || !(s.speak_replies || handsFree.current)) return;
      const whole = await say(spokenText(text, t("codeOmitted"), spokenCode), {
        mode: s.speak_mode ?? s.mode,
        session,
        language: locale,
        rate: s.rate ?? 1,
      });
      // It goes on until the person says nothing, stops it, or leaves.
      const goOn = (handsFree.current && !once.current) || s.conversation;
      if (whole && inFrontNow.current && voice.able && goOn) talk(true);
      else handsFree.current = false;
    };
  });
  // From a widget of this phone.
  useStart(!settings.isPending, (start) => {
    if (start === "talk" && voice.able) return talk(true);
    if (start !== "picture") return input.current?.focus();
    takePicture()
      .then((files) => {
        if (!files) return setError(t("cameraDenied"));
        setMessage((m) => ({ ...m, draft: addFiles(m.draft, files, null) }));
      })
      .catch((e: unknown) => setError(said(e)));
  });
  const wake = useWake();
  const talking = voice.phase !== "idle" || voice.toRead !== null;
  useEffect(() => setWake({ talking }), [talking]);
  const answered = useRef(wake.heard);
  useEffect(() => {
    if (answered.current === wake.heard) return;
    answered.current = wake.heard;
    if (voice.able) talk(true, true);
    else setError(t("voiceFailed"));
  });
  const inFrontNow = useRef(inFront);
  useEffect(() => {
    inFrontNow.current = inFront;
  }, [inFront]);

  const current = cards.find((c) => turns.some((x) => x.runId === c.run_id))?.id ?? null;

  useSeen("run", front?.runId);

  // What the sphere says: the voice first, then the request, then whether the instance answers.
  const doing = last ? presenceOf(last.view) : "idle";
  const done = useJust(doing === "success" ? last?.runId : undefined);
  const state: PresenceState =
    voice.phase !== "idle"
      ? voice.phase === "transcribing"
        ? "transcribing"
        : "listening"
      : doing !== "idle" && doing !== "success"
        ? doing
        : done
          ? "success"
          : me.isError
            ? "offline"
            : wake.state === "watching"
              ? "watching"
              : "idle";
  /** The room over the composer: what the sphere and the words share. */
  const [room, setRoom] = useState(0);
  const window = useWindowDimensions();
  const insets = useSafeAreaInsets();
  const under = insets.top + (demo ? LEAVE_HEIGHT : 0);
  const screen = { width: window.width, height: room || window.height * 0.8, top: under, composer: 0 };
  // From its first words the answer needs the screen: the sphere is a small one, on the line of what it says.
  // Where the conversation is read as such, it is so from the first question.
  const small = threaded || paged || !sphere || made.sphere === "small";
  const reading = !!last?.view.text || (small && turns.length > 0);
  const action = useProjected(last?.view, preview && sphere && !reading && !isTight(screen), projection);
  /** The way out of the demo: the sphere is beside it once they talk, under it at rest and with a hologram. */
  const [leaveWidth, setLeaveWidth] = useState(0);
  const pagesHere = usePagesHere();
  const tg = useTranslations("shared.pages");
  const beside =
    reading || (turns.length > 0 && !action && window.width / 2 + 60 < window.width - 12 - leaveWidth);
  const top = beside ? insets.top : under;
  const aside = {
    top: top + (ASIDE.line - ASIDE_LINE) / 2,
    start: sphere ? ASIDE.edge + ASIDE.size + 14 : ASIDE.edge,
    end: (demo ? leaveWidth + 24 : ASIDE.edge) + (pagesHere ? 44 : 0),
  };
  const places = placesOf({ ...screen, top }, turns.length > 0, action !== undefined, {
    offering: !!demo,
    reading,
    bare: !sphere,
    rtl: I18nManager.isRTL,
  });
  const words = useGlide(places.words);
  /** How tall what it says beside the small sphere is: more than two lines push what is read down. */
  const [line, setLine] = useState(0);
  const waiting = useInboxCount().data?.pending_approvals ?? 0;

  /** A touch on the sphere: they talk together, or the keyboard opens where this phone cannot hear. */
  const touched = () => {
    if (voice.phase === "listening") voice.finish();
    else if (voice.phase !== "idle") return;
    else if (speaking) stopSpeaking();
    else if (voice.able) talk(true);
    else input.current?.focus();
  };
  // The first visit is shown around once the screen is there.
  const choices = useChoices();
  const first = choices !== null && !choices.shownAround && !!me.data && inFront;
  useEffect(() => {
    if (!first) return;
    const soon = setTimeout(() => goGuide(0), 900);
    return () => clearTimeout(soon);
  }, [first]);

  /** What a request is doing; one that waits at a limit says so itself, with the ways on. */
  const now = ({ runId, view }: Turn, line = false) =>
    !isTerminal(view.phase) &&
    !(view.phase === "paused" && view.limit) && (
      <RunNow
        key={runId}
        runId={runId}
        view={view}
        stages={stagesOf(view, subjectOf)}
        stopping={stopping === runId}
        line={line}
        onAsks={runId === last?.runId ? goToAsks : undefined}
        onError={(e) => setError(said(e))}
      />
    );

  const shown = paged ? (front ? [front] : []) : turns;
  const name = me.data?.user.first_name || me.data?.user.display_name;
  return (
    <View style={[styles.fill, { backgroundColor: theme.bg }]}>
      {sphere ? (
        <Sky
          spin={spin}
          projection={projection}
          ink={ink}
          state={state}
          mark={secret}
          places={places}
          composer={window.height - room}
          paused={!inFront}
          calm={made.sky === "calm"}
        />
      ) : (
        light && <Morning />
      )}
      <AboveKeyboard>
        <View style={styles.fill} onLayout={(e) => setRoom(e.nativeEvent.layout.height)}>
          <Animated.View style={{ height: words }} />
          {last && busy && reading && <View style={{ height: Math.max(0, line - ASIDE_LINE) }} />}
          {/* Under the sphere, as it says it. */}
          {last && busy && (
            <View
              style={reading ? [styles.line, aside] : styles.now}
              onLayout={(e) => setLine(e.nativeEvent.layout.height)}
            >
              {now(last, reading)}
            </View>
          )}
          {reading && !busy && front?.view.phase === "succeeded" && !front.loading && (
            <View style={[styles.line, aside]}>
              <RunDone view={front.view} />
            </View>
          )}
          {paged && (turns.length > 1 || earlier !== "none") && (
            <PageArrows
              at={at}
              count={turns.length}
              earlier={earlier !== "none"}
              reading={earlier === "reading"}
              onGo={goTo}
            />
          )}
          <View style={[styles.page, reading && styles.read]} {...pages}>
            <ScrollView
              ref={scroll}
              contentContainerStyle={styles.list}
              keyboardShouldPersistTaps="handled"
              onLayout={(e) => {
                setSeenIn(e.nativeEvent.layout.height);
                land();
              }}
              onContentSizeChange={land}
              onScrollBeginDrag={() => {
                question.current.held = false;
                asks.current.there = false;
              }}
              // What is read stays where it is while the earlier ones come above it.
              maintainVisibleContentPosition={threaded ? { minIndexForVisible: 1 } : undefined}
              scrollEventThrottle={100}
              onScroll={(e) => {
                const above = e.nativeEvent.contentOffset.y;
                if (threaded && earlier === "more" && !question.current.held && above < SOON)
                  void readEarlier();
              }}
              // The head of each answer, and its end, which takes the head away with it.
              stickyHeaderIndices={shown.flatMap((_, i) => [i * PARTS + 2, i * PARTS + 4])}
            >
              {/* Always there, whatever is in it: the scroll view counts what it holds. */}
              <View>
                {threaded && earlier !== "none" && earlier !== "more" && (
                  <Earlier failed={earlier === "failed"} onAgain={() => void readEarlier()} />
                )}
              </View>
              {turns.length === 0 && (
                <View style={styles.rest}>
                  {me.data ? (
                    made.greeting === "hidden" ? null : (
                      <Text
                        accessibilityRole="header"
                        textBreakStrategy="balanced"
                        lineBreakStrategyIOS="push-out"
                        style={[styles.hello, styles.over, overSky(theme), { color: theme.text }]}
                      >
                        {name ? t("hello", { name }) : ts("presence.greeting")}
                      </Text>
                    )
                  ) : me.isError ? (
                    <>
                      <Text
                        accessibilityRole="alert"
                        style={[styles.away, styles.over, overSky(theme), { color: theme.text }]}
                      >
                        {me.error instanceof ApiError && me.error.status > 0
                          ? tc("error")
                          : tc("offline", { host: instance?.name ?? "" })}
                      </Text>
                      <Button
                        small
                        kind="plain"
                        label={tc("retry")}
                        busy={me.isFetching}
                        onPress={() => void qc.invalidateQueries()}
                      />
                    </>
                  ) : (
                    <Waiting>
                      <View style={styles.rest}>
                        <Bone width="68%" height={26} round={13} />
                      </View>
                    </Waiting>
                  )}
                  {waiting > 0 && (
                    <Button
                      small
                      kind="plain"
                      label={tp("approvals", { count: waiting })}
                      onPress={() => router.navigate("/inbox")}
                    />
                  )}
                  {lost && (
                    <Button
                      small
                      kind="plain"
                      label={tp("start")}
                      busy={sending}
                      onPress={() => void send(asking(tp("startAsk")), true, true)}
                    />
                  )}
                  {comes && (
                    <Button
                      small
                      kind="plain"
                      label={tp("fromAnother")}
                      onPress={() => router.push("/import")}
                    />
                  )}
                  {demo && (
                    <DemoRequests requests={demo.requests} onAsk={(text) => void send(asking(text, usual))} />
                  )}
                </View>
              )}
              {shown.flatMap((turn) => [
                <View
                  key={`${turn.runId}-asked`}
                  style={styles.asked}
                  onLayout={(e) => {
                    const { y, height } = e.nativeEvent.layout;
                    placed.current.set(turn.runId, { y, height });
                    if (turn !== front) return;
                    question.current.y = y;
                    setAskedIn(height);
                    land();
                  }}
                >
                  <Asked
                    id={turn.runId}
                    view={turn.view}
                    handedBy={turn.view.handedBy}
                    onEdit={canEdit && !turn.view.handedBy ? () => void change(turn) : undefined}
                    again={againOf(turn)}
                    edited={message.edits?.id === turn.runId}
                    onCompared={canCompare ? (ids) => compared(turn, ids) : undefined}
                    versions={{
                      all: turn.versions ?? [],
                      going: changing,
                      onGo: (id) => void goToVersion(id),
                    }}
                  >
                    {turn.text}
                  </Asked>
                  <Sent runId={turn.runId} names={turn.files} />
                  {!(isTerminal(turn.view.phase) && turn.view.text) && !turn.loading && (
                    <RunSteps
                      runId={turn.runId}
                      stages={stagesOf(turn.view, subjectOf)}
                      steps={turn.view.steps}
                    />
                  )}
                  {!turn.loading && (
                    <>
                      <WorkLog view={turn.view} done={isTerminal(turn.view.phase)} />
                      <Checked check={turn.view.check} done={isTerminal(turn.view.phase)} />
                    </>
                  )}
                  {turn === last && hurrying?.late && (
                    <LateNote hurrying={hurrying} minutes={hurrying.late} />
                  )}
                  {small && turn === last && busy && !turn.view.text && (
                    <LivePreview view={turn.view} wished={preview} />
                  )}
                </View>,
                // One view, whatever is in it: the scroll view counts them.
                <View key={`${turn.runId}-head`}>
                  <AnswerHead id={turn.runId} view={turn.view} again={againOf(turn)} />
                </View>,
                <View
                  key={`${turn.runId}-answer`}
                  style={[styles.turn, turn === front && { minHeight: seenIn - BELOW - askedIn }]}
                  onLayout={turn === last ? (e) => (asks.current.answer = e.nativeEvent.layout.y) : undefined}
                >
                  {turn.loading ? (
                    <Waiting>
                      <View style={styles.coming}>
                        <Bone width="92%" />
                        <Bone width="70%" />
                      </View>
                    </Waiting>
                  ) : (
                    <AnswerCard
                      id={turn.runId}
                      question={turn.text}
                      view={turn.view}
                      stages={stagesOf(turn.view, subjectOf)}
                      ask={(answer, given) => void send(asking(answer, { ...usual, ...given }), true)}
                      asking={sending || busy}
                      followed={turn !== last}
                      compared={
                        canCompare
                          ? {
                              onStarted: (ids) => compared(turn, ids),
                              onGo: (id) => void goToVersion(id),
                            }
                          : undefined
                      }
                    />
                  )}
                  {turn.view.steps.some((s) => s.tool === "delegate") && (
                    <Helpers runId={turn.runId} busy={!isTerminal(turn.view.phase)} />
                  )}
                  {approvalBatches(turn.view.approvals).map((asked) => (
                    <View
                      key={asked[0].id}
                      style={styles.asks}
                      onLayout={
                        turn === last && asked.some((a) => a.id === waitsFor)
                          ? (e) => (asks.current.card = e.nativeEvent.layout.y)
                          : undefined
                      }
                    >
                      <ApprovalCard
                        asked={asked}
                        accepting={turn === last ? accepting : null}
                        waits={turn.view.phase === "waiting_user"}
                        onWords={turn === last ? () => input.current?.focus() : undefined}
                      />
                    </View>
                  ))}
                  {turn.view.steps
                    .filter((s) => s.tool === "api_connect" && s.status === "succeeded" && s.subject)
                    .map((s) => (
                      <ApiProposal key={s.id} id={s.subject?.id ?? ""} />
                    ))}
                  {turn.view.steps
                    .filter((s) => s.tool === "connect_mcp_server" && s.status === "succeeded" && s.subject)
                    .map((s) => (
                      <McpProposal key={s.id} id={s.subject?.id ?? ""} />
                    ))}
                  {turn.view.steps
                    .filter((s) => s.subject?.kind === "proposal" && s.status === "succeeded")
                    .map((s) => (
                      <Proposal
                        key={s.id}
                        id={s.subject?.id ?? ""}
                        ask={(text) => void send(asking(text, usual), true)}
                        asking={sending || busy}
                      />
                    ))}

                  {/* One for each service: those before it are in the same answer of the web app. */}
                  {screensOf(turn.view.steps)
                    .filter((s) => !s.earlier)
                    .map((s) => (
                      <ServerScreen key={s.id} id={s.id} runId={turn.runId} />
                    ))}
                  <SitesRefused
                    steps={turn.view.steps}
                    onRetry={
                      isTerminal(turn.view.phase) && !busy && !sending
                        ? () => launchAgain(turn, null)
                        : undefined
                    }
                  />
                  {turn.view.unseen && (
                    <PicturesNote
                      unseen={turn.view.unseen}
                      onChoose={() => setPane("model")}
                      busy={sending || busy}
                      onAgain={isTerminal(turn.view.phase) ? (model) => launchAgain(turn, model) : undefined}
                    />
                  )}
                  {turn.view.phase === "paused" && turn.view.limit && (
                    <AtLimit runId={turn.runId} limit={turn.view.limit} />
                  )}
                  {!isTerminal(turn.view.phase) && <RunHeld runId={turn.runId} view={turn.view} />}
                  {/* The last one is stopped where the person writes. */}
                  {turn !== last && !isTerminal(turn.view.phase) && (
                    <View style={styles.status}>
                      {now(turn)}
                      <Button small kind="plain" label={t("stop")} onPress={() => stop(turn.runId)} />
                    </View>
                  )}
                  {turn.view.phase === "failed" && !turn.loading && (
                    <RunFailed
                      view={turn.view}
                      busy={sending}
                      onAgain={turn === last ? () => void retry(turn, message.model) : undefined}
                      onChoose={() => setPane("model")}
                    />
                  )}
                  {turn.view.filed && (
                    <TopicNote runId={turn.runId} filed={turn.view.filed} onMoved={setHeld} />
                  )}
                  {turn.view.phase === "cancelled" && (
                    <>
                      <Note over>{`${t("cancelled")} ${ts("message.again.goesOn")}`}</Note>
                      <View style={styles.ways}>
                        <Button
                          small
                          kind="plain"
                          label={ts("message.again.name")}
                          busy={sending}
                          disabled={busy}
                          onPress={() => void retry(turn, message.model)}
                        />
                      </View>
                    </>
                  )}
                </View>,
                <View key={`${turn.runId}-end`} />,
              ])}
            </ScrollView>
          </View>
        </View>

        <View style={styles.foot}>
          <View style={styles.ways}>
            <RequestPill cards={cards} current={current} onOpen={(c) => void openCard(c)} onNew={leave} />
            {turns.length > 0 && <Button small kind="plain" label={tn("new")} onPress={leave} />}
            <WakeChip short={turns.length > 0} />
          </View>
          {secret && <PrivateChip how={secret} conversation={conversation} onLeave={leave} />}
          {held && <TopicChip id={held.id} title={held.title} onLeave={() => setHeld(null)} />}
          <Composer
            ref={guided.composer}
            input={input}
            message={message}
            pane={pane}
            onPane={setPane}
            onChange={(change) => {
              setError(null);
              setMessage(change);
            }}
            onSend={() => void send(message)}
            onStop={() => last && stop(last.runId)}
            apart={turns.length > 0}
            onAlone={message.edits ? undefined : sendAlone}
            busy={busy}
            awaited={awaited}
            stopping={busy && stopping === last?.runId}
            sending={sending}
            uploading={uploading}
            told={busy ? told : null}
            error={error}
            voice={voice}
            onTalk={talk}
            onOpen={(r) => void openCard(r)}
            accepting={accepting}
            hurrying={hurrying}
          />
        </View>
      </AboveKeyboard>
      {sphere && (
        <Orb
          ref={guided.sphere}
          box={places.orb}
          spin={spin}
          label={
            state === "working" && action
              ? ts("hologram", { action: toolName(action.tool, action.title) })
              : `Bragnan. ${tp(`state.${state}`)}`
          }
          hint={t("touch")}
          busy={busy}
          onTouch={touched}
        />
      )}
      <VoiceFirst voice={voice} />
      {demo && (
        <View
          style={[styles.leave, { top: insets.top }]}
          onLayout={(e) => setLeaveWidth(e.nativeEvent.layout.width)}
        >
          <LeaveDemo />
        </View>
      )}
      {pagesHere && (
        // The other side of the home screen (ADR-0260), where the web has its button too.
        <View style={[styles.leave, { top: insets.top, end: demo ? leaveWidth + 20 : 12 }]}>
          <IconButton icon="pages" tone="accent" label={tg("open")} onPress={() => router.push("/pages")} />
        </View>
      )}
    </View>
  );
}

/** Above the first request of a conversation: the earlier ones are on their way, or could not be read. */
function Earlier({ failed, onAgain }: { failed: boolean; onAgain: () => void }) {
  const t = useTranslations("shared.thread");
  return (
    <View style={styles.earlier}>
      {failed ? (
        <>
          <Notice>{t("notRead")}</Notice>
          <Button small kind="plain" label={t("again")} onPress={onAgain} />
        </>
      ) : (
        <Note over>{t("reading")}</Note>
      )}
    </View>
  );
}

/** For a moment after a request succeeded, once each. */
function useJust(id: string | undefined): boolean {
  const [over, setOver] = useState<string>();
  useEffect(() => {
    if (!id) return;
    const gone = setTimeout(() => setOver(id), 1600);
    return () => clearTimeout(gone);
  }, [id]);
  return id !== undefined && over !== id;
}

/** Goes to its next value gently, at the pace of the sphere. */
function useGlide(to: number): Animated.Value {
  const still = useStill();
  const [at] = useState(() => new Animated.Value(to));
  useEffect(() => {
    if (still) return at.setValue(to);
    const go = Animated.timing(at, {
      toValue: to,
      duration: 480,
      easing: Easing.out(Easing.cubic),
      useNativeDriver: false,
    });
    go.start();
    return () => go.stop();
  }, [at, to, still]);
  return at;
}

const styles = StyleSheet.create({
  fill: { flex: 1 },
  // What scrolls away goes under the round corners of the head that stays. Around the scroll view: on itself, Android
  // gives that head no height.
  page: { flex: 1, marginHorizontal: 16 },
  read: { overflow: "hidden", borderTopLeftRadius: 14, borderTopRightRadius: 14 },
  list: { paddingBottom: BELOW },
  rest: { alignItems: "center", gap: 14 },
  leave: { position: "absolute", end: 12, height: ASIDE.line, justifyContent: "center" },
  away: { fontSize: 17, lineHeight: 25, textAlign: "center" },
  over: { paddingHorizontal: 16, paddingVertical: 6, overflow: "hidden" },
  hello: { fontSize: 27, lineHeight: 34, fontWeight: "600", letterSpacing: -0.6, textAlign: "center" },
  earlier: { alignItems: "center", gap: 8, paddingBottom: 14 },
  asked: { gap: 8, paddingBottom: 8 },
  turn: { gap: 8, paddingBottom: 16 },
  asks: { gap: 8 },
  coming: { gap: 9, paddingVertical: 8 },
  answers: { flexDirection: "row", flexWrap: "wrap", gap: 8 },
  now: { paddingHorizontal: 16, paddingBottom: 12 },
  // Beside the small sphere.
  line: {
    position: "absolute",
    zIndex: 1,
  },
  status: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 8 },
  foot: { paddingHorizontal: 12, paddingBottom: 10, paddingTop: 4, gap: 8 },
  // What goes with the next message, on as many lines as a narrow phone needs.
  ways: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", justifyContent: "center", gap: 8 },
});

/**
 * A request that waits at a limit with what it found (ADR-0098): which limit, and the three ways on:
 * more of the instance's limits, a new budget or time, or its conclusion now.
 */
function AtLimit({ runId, limit }: { runId: string; limit: string }) {
  const t = useTranslations("shared.atLimit");
  const tc = useTranslations("common");
  const tp = useTranslations("pick");
  const api = useApi();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const [editing, setEditing] = useState(false);
  const run = useQuery({
    queryKey: ["run", runId],
    staleTime: 0,
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}", { params: { path: { id: runId } } })),
  });
  const habits = useHabits();
  const better = habits.data?.proposals.find((p) => p.limit?.reason === limit);
  // More of the instance's limits does nothing to one the person gave.
  const own =
    limit === "request_budget" ||
    limit === "cost_unknown" ||
    (limit === "time_limit" && run.data?.time_limit_min != null);
  const act = (call: () => Promise<unknown>) => {
    setBusy(true);
    setFailed(false);
    void call()
      .then(() => setEditing(false))
      .catch(() => setFailed(true))
      .finally(() => setBusy(false));
  };
  const change = (body: { more: true } | { budget_micros: number | null; time_limit_min: number | null }) =>
    act(() => unwrap(api.PATCH("/api/v1/runs/{id}/limits", { params: { path: { id: runId } }, body })));
  return (
    <View style={{ gap: 8 }}>
      <Note over>{t.has(`why.${limit}`) ? t(`why.${limit}`) : t("why.max_steps")}</Note>
      <View style={styles.answers}>
        {!own && <Button small label={t("more")} disabled={busy} onPress={() => change({ more: true })} />}
        <Button
          small
          kind={own ? "primary" : "plain"}
          label={t("change")}
          disabled={busy || !run.data}
          onPress={() => setEditing(true)}
        />
        <Button
          small
          kind="plain"
          label={t("conclude")}
          disabled={busy}
          onPress={() =>
            act(() => unwrap(api.POST("/api/v1/runs/{id}/conclude", { params: { path: { id: runId } } })))
          }
        />
      </View>
      <Note over>{t(limit === "cost_unknown" ? "hintCost" : own ? "hintOwn" : "hint")}</Note>
      {!own && better && <HabitProposalCard proposal={better} onRaised={() => change({ more: true })} />}
      {failed && <Notice tone="danger">{tc("error")}</Notice>}
      <Sheet open={editing} title={t("change")} close={tp("close")} onClose={() => setEditing(false)}>
        {run.data && (
          <LimitsForm
            initial={{
              budgetMicros: run.data.budget_micros ?? null,
              minutes: run.data.time_limit_min ?? null,
            }}
            busy={busy}
            onSubmit={(l) => change({ budget_micros: l.budgetMicros, time_limit_min: l.minutes })}
          />
        )}
      </Sheet>
    </View>
  );
}
