"use client";

import { ActionIcon, Anchor, Menu, Progress, Switch, Textarea, Tooltip } from "@mantine/core";
import { useMediaQuery } from "@mantine/hooks";
import {
  IconArrowUp,
  IconBolt,
  IconBulb,
  IconCheck,
  IconChecks,
  IconChevronDown,
  IconCoins,
  IconCpu,
  IconHelp,
  IconHistory,
  IconHourglass,
  IconLanguage,
  IconMessagePlus,
  IconMicrophone,
  IconPaperclip,
  IconPhone,
  IconPinned,
  IconPlayerStopFilled,
  IconPlus,
  IconRestore,
  IconRocket,
  IconRun,
  IconShieldCheck,
  IconShieldQuestion,
  IconTargetArrow,
  IconTelescope,
  IconVolumeOff,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ClipboardEvent,
  type FormEvent,
  type ReactNode,
} from "react";
import { flushSync } from "react-dom";
import { useCan, useOffered } from "@/lib/access";
import { Notice } from "@/components/Notice";
import { useMe, useModelChoice, useVoiceSettings, type RecentRequest } from "@/lib/api";
import { activeChoice, stillChoosable } from "@bragnan/client/modelChoice";
import {
  addFiles,
  addText,
  emptyDraft,
  excess,
  insertAt,
  MAX_ATTACHMENTS,
  MAX_CHARACTERS,
  pasteOf,
  removeItem,
  sameFiles,
  sentDraft,
  uploadName,
  withReferences,
  type Draft,
  type DraftItem,
} from "@bragnan/client/draft";
import { useCssSize } from "@/lib/cssSize";
import { keepMessage, keptMessage } from "@/lib/fileDrafts";
import { commandsOf, matching, taken } from "@bragnan/client/commands";
import {
  asUsual,
  withOption,
  NO_OPTIONS,
  sameOptions,
  sameUsual,
  type RequestOptions,
} from "@bragnan/client/requestLimits";
import { offersThinking, thinkingOff, type Thinking } from "@bragnan/client/thinking";
import { urgentRule } from "@bragnan/client/urgent";
import type { Accepting } from "@/lib/accepting";
import type { Hurrying } from "@/lib/hurrying";
import type { Private } from "@/lib/requestLimits";
import { useUrgentRule } from "@/lib/preferences";
import { useUsual } from "@/lib/usual";
import { LOW } from "@/lib/screen";
import { speaker, useSpeaking } from "@/lib/speaker";
import { useUi } from "@/lib/store";
import { Attachments } from "./composer/Attachments";
import { BrowserVoice } from "./composer/BrowserVoice";
import { COMMANDS_ID, CommandMenu, commandId, type Command } from "./composer/CommandMenu";
import { useHold } from "./composer/useHold";
import { VoiceTrouble } from "./composer/VoiceTrouble";
import { LiveWords } from "./composer/LiveWords";
import { useVoice } from "./composer/useVoice";
import { VoicePill } from "./composer/VoicePill";
import { ModelChip } from "./composer/ModelChip";
import { ThinkingPicker } from "./composer/ThinkingPicker";
import { PrivateChip } from "./composer/PrivateChip";
import { AcceptChip, FastChip, RequestChips } from "./composer/RequestChips";
import { MenuCheck } from "./MenuCheck";
import { EditingChip, NewTopicChip, TopicChip } from "./composer/TopicChip";
import { useNotify } from "./panels/ui";
import { ModelPicker, choicePlace } from "./composer/ModelPicker";
import { PrivateIcon } from "./PrivateIcon";
import { useCurrentWorkspace } from "./WorkspaceIcon";
import { AutomationTemplates, BLANK } from "./AutomationTemplates";
import { DisabledReason } from "./Explain";
import { FormModal } from "./FormModal";
import { RequestLimitsForm } from "./run/RequestLimits";
import { RecentRequests } from "./RecentRequests";

const textFile = (name: string, text: string) => new File([text], name, { type: "text/plain" });

/** A file ready to be uploaded: the name it gets in Files, and the one the message shows. */
export interface OutgoingFile {
  file: File;
  name: string;
  label: string;
  /** Its id in Files, when it is there already: nothing to upload. */
  sent?: string;
}

export interface ComposerProps {
  /** Whether the agent runtime can accept requests (a model provider is configured). */
  canSend: boolean;
  busy: boolean;
  locale: string;
  /** Attachments are offered only when file storage is available to receive them. */
  attachments?: boolean;
  /** Progress (0..1) of the attachments being uploaded before the message is sent. */
  uploading?: number | null;
  /** Resolves to false when the message did not leave: what was written comes back. */
  onSend?: (
    text: string,
    files: OutgoingFile[],
    newTopic: boolean,
    options: RequestOptions,
    /** The request whose message this one replaces (ADR-0199). */
    edits?: string,
  ) => Promise<boolean>;
  onStop?: () => void;
  /** The request on screen was asked to stop, and ends in a moment. */
  stopping?: boolean;
  /** While busy, sending adds an instruction to the request in progress. */
  onSteer?: (text: string) => void;
  /** The request waits for the person: what they write answers it, and what waits is not done. */
  awaited?: boolean;
  /** Reopens a past request (the history button is shown when given). */
  onOpenRecent?: (r: RecentRequest) => void;
  /**
   * Called instead of sending while no model is connected (`canSend` false): what was written
   * stays. Without it, sending is disabled until one is.
   */
  onUnavailable?: () => void;
  /** Why nothing can be sent, when it is not for want of a model. */
  unavailable?: string;
  /** A request is on screen: the next message goes on with it, unless it is sent as a new topic. */
  onTopic?: boolean;
  /** The topic the message goes on with (its card was opened), and the way out of it. */
  topic?: { id: string; title: string; onLeave: () => void } | null;
  /** The conversation on screen is private: what follows is too, until the person leaves it. */
  secret?: { how: Private; onLeave: () => void; onDelete: () => void } | null;
  /** Whether what is done in the conversation on screen is accepted beforehand (ADR-0283). */
  accepting?: Accepting | null;
  /** The request at work, which can be asked for a quick answer (ADR-0286). */
  hurrying?: Hurrying | null;
  /** Above the box, in the bar that stays at the bottom. */
  above?: ReactNode;
  /** In a widget of a page (ADR-0260), at its place there, and not at the bottom of the screen. */
  within?: boolean;
  /** Who reads what is written, while a shared space is open (ADR-0271). */
  audience?: ReactNode;
  /** Everybody in that space reads it. */
  together?: boolean;
}

export function Composer({
  canSend,
  busy,
  locale,
  attachments = false,
  uploading = null,
  onSend,
  onStop,
  stopping = false,
  onSteer,
  awaited = false,
  onOpenRecent,
  onUnavailable,
  unavailable,
  onTopic = false,
  topic = null,
  secret = null,
  accepting = null,
  hurrying = null,
  above,
  within = false,
  audience,
  together = false,
}: ComposerProps) {
  const t = useTranslations("composer");
  const tc = useTranslations("common");
  const tk = useTranslations("thinking");
  const tm = useTranslations("message");
  const tco = useTranslations("commands");
  const tp = useTranslations("private");
  const tu = useTranslations("urgent");
  const tv = useTranslations("selfCheck");
  const tg = useTranslations("asGoal");
  const ta = useTranslations("acceptAll");
  const tf = useTranslations("fast");
  const tus = useTranslations("usual");
  const notify = useNotify();
  const urgent = urgentRule(useUrgentRule()[0]);
  const [text, setText] = useState("");
  const [draft, setDraft] = useState<Draft>(emptyDraft);
  const [dragging, setDragging] = useState(false);
  const [newTopic, setNewTopic] = useState(false);
  // What the next request is given beyond the instance's limits (ADR-0098): what they usually give (ADR-0269), until they
  // change it for this message.
  const [usual, keepUsual] = useUsual();
  const [own, setOwn] = useState<RequestOptions | null>(null);
  const wanted = own ?? usual;
  // A goal is one person's: it is not given to a space.
  const options = useMemo(
    () => (together && wanted.goal && !wanted.private ? { ...wanted, goal: false } : wanted),
    [together, wanted],
  );
  const setOptions = (to: RequestOptions | ((was: RequestOptions) => RequestOptions)) =>
    setOwn((was) => (typeof to === "function" ? to(was ?? usual) : to));
  const [limitsOpen, setLimitsOpen] = useState(false);
  const [thinkingOpen, setThinkingOpen] = useState(false);
  const mayResearch = useCan("deep_research");
  const checks = useOffered("self_check");
  const goals = useOffered("goals");
  const mayAccept = useOffered("accept_all");
  const mayHurry = useOffered("fast");
  const mayGoOn = useCan("automations");
  const fileInput = useRef<HTMLInputElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const low = useMediaQuery(LOW, false, { getInitialValueInEffect: false });
  const listenRequest = useUi((s) => s.listenRequest);
  const composerDraft = useUi((s) => s.composerDraft);
  const setComposerDraft = useUi((s) => s.setComposerDraft);
  // A message sent before, back here to be changed (ADR-0199).
  const editing = useUi((s) => s.editing);
  const setEditing = useUi((s) => s.setEditing);
  const [replacing, setReplacing] = useState(false);
  const person = useMe().data?.user.id;
  const conversation = useVoiceSettings().data?.conversation ?? false;
  // Choosing the model (ADR-0076): what the open space allows, and what is chosen.
  const place = choicePlace(useCurrentWorkspace());
  const choice = useModelChoice(place);
  const nextModel = useUi((s) => s.nextModel);
  const setNextModel = useUi((s) => s.setNextModel);
  const setModelPicker = useUi((s) => s.setModelPicker);
  const [moreOpen, setMoreOpen] = useState(false);
  const interprets = useOffered("interpreter");
  const talks = useOffered("live_talk");
  const openTalk = useUi((s) => s.setTalkOpen);
  const openInterpreter = useUi((s) => s.setInterpreterOpen);
  const openPanel = useUi((s) => s.openPanel);
  // The commands of a message that begins with a slash: the one the arrows are on, and the text left as it is.
  const [pointed, setPointed] = useState<string | null>(null);
  const [asWritten, setAsWritten] = useState<string | null>(null);
  const tr = useTranslations();
  const chosen = activeChoice(nextModel, choice.data?.kept);
  const choiceOff = choice.data
    ? choice.data.allowed
      ? null
      : t(choice.data.off_by === "workspace" ? "modelOffHere" : "modelOffInstance")
    : t("modelLoading");
  // How much it thinks (ADR-0170): why nothing can be chosen, and why what was chosen no longer can.
  const thinkingClosed = thinkingOff(choice.data, nextModel);
  const thinkingLost = options.thinking && thinkingOff(choice.data, nextModel, options.thinking);
  // A model chosen for the next message that can no longer be chosen here is let go.
  useEffect(() => {
    const kept = stillChoosable(nextModel, choice.data?.models);
    if (kept !== nextModel) setNextModel(kept);
  }, [nextModel, choice.data?.models, setNextModel]);
  const templates = useUi((s) => s.automationTemplates);
  const setTemplates = useUi((s) => s.setAutomationTemplates);
  // A template was picked: its first blank is selected, to type over it.
  const selectBlank = useRef(false);
  useEffect(() => {
    if (!selectBlank.current) return;
    selectBlank.current = false;
    const el = input.current;
    if (!el) return;
    el.focus();
    const at = text.indexOf(BLANK);
    if (at >= 0) el.setSelectionRange(at, at + BLANK.length);
  }, [text]);
  const speaking = useSpeaking();
  // The latest values, for callbacks that outlive a render (voice, a message that comes back).
  const latest = useRef({ text, draft, newTopic, options, busy, canSend, conversation });
  useEffect(() => {
    latest.current = { text, draft, newTopic, options, busy, canSend, conversation };
  });

  // What was being written comes back with the page: the server may have restarted meanwhile. Not in
  // private: nothing of it stays anywhere.
  const inPrivate = secret !== null || Boolean(options.private);
  const restored = useRef(false);
  useEffect(() => {
    if (!restored.current) {
      restored.current = true;
      const kept = keptMessage();
      if (kept) queueMicrotask(() => setText((now) => now || kept));
      return;
    }
    // What waits under the message being changed is what comes back.
    if (!editing) keepMessage(inPrivate ? "" : text);
  }, [text, inPrivate, editing]);

  // The message being changed takes the place of what was being written, which comes back after it.
  const aside = useRef<{
    text: string;
    draft: Draft;
    newTopic: boolean;
    options: RequestOptions;
    model: typeof nextModel;
  } | null>(null);
  useEffect(() => {
    const { text, draft, newTopic, options } = latest.current;
    if (editing) aside.current ??= { text, draft, newTopic, options, model: useUi.getState().nextModel };
    const filled = editing
      ? {
          text: editing.text,
          draft: sentDraft(editing.files, (f) => new File([], f.name, { type: f.mime })),
          newTopic: false,
          options: editing.options,
          model: null,
        }
      : aside.current;
    if (!filled) return;
    if (!editing) aside.current = null;
    setNextModel(filled.model);
    queueMicrotask(() => {
      flushSync(() => {
        setText(filled.text);
        setDraft(filled.draft);
        setNewTopic(filled.newTopic);
        setOwn(filled.options);
      });
      const el = input.current;
      if (!editing || !el) return;
      el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
      el.scrollTop = el.scrollHeight;
    });
  }, [editing, setNextModel]);

  // A request prepared elsewhere replaces the text, for the person to read, change and send.
  useEffect(() => {
    if (composerDraft === null) return;
    const files = useUi.getState().composerFiles;
    setComposerDraft(null);
    queueMicrotask(() => {
      setText(composerDraft);
      if (files.length > 0) setDraft((d) => addFiles(d, files, null));
    });
  }, [composerDraft, setComposerDraft]);

  const addPicked = useCallback((list: FileList) => {
    const files = Array.from(list);
    setDraft((d) => addFiles(d, files, null));
  }, []);

  const onPaste = (e: ClipboardEvent) => {
    if (!attachments) return;
    const { files, types } = e.clipboardData;
    const paste = pasteOf({
      files: Array.from(files),
      text: e.clipboardData.getData("text/plain"),
      html: types.includes("text/html"),
    });
    if (!paste) return;
    e.preventDefault();
    setDraft((d) =>
      paste.kind === "files"
        ? addFiles(d, paste.files, (n) => t("attachments.pastedImage", { n }))
        : addText(d, paste.text, (n) => t("attachments.pastedText", { n }), textFile),
    );
  };

  /** The message as the server gets it, and how far over its limits it is. */
  const see = useCallback((name: string) => t("attachments.see", { name }), [t]);
  const overOf = useCallback(
    (value: string, items: DraftItem[]) => excess(withReferences(value, items, see), items),
    [see],
  );

  /** A pasted text goes back in the message, where the cursor is. */
  const insert = (item: DraftItem) => {
    const el = input.current;
    const at = insertAt(
      text,
      item.text ?? "",
      el?.selectionStart ?? text.length,
      el?.selectionEnd ?? text.length,
    );
    flushSync(() => {
      setText(at.text);
      setDraft((d) => removeItem(d, item.key));
    });
    el?.focus();
    el?.setSelectionRange(at.cursor, at.cursor);
  };
  const insertProblem = (item: DraftItem) =>
    overOf(text + (item.text ?? ""), removeItem(draft, item.key).items).characters > 0
      ? t("attachments.insertTooLong", { max: MAX_CHARACTERS })
      : null;

  // Window-level drag & drop so files can be dropped anywhere on the presence screen.
  useEffect(() => {
    if (!attachments) return;
    let depth = 0;
    const enter = (e: DragEvent) => {
      if (!e.dataTransfer?.types.includes("Files")) return;
      depth++;
      setDragging(true);
    };
    const leave = () => {
      depth = Math.max(0, depth - 1);
      if (depth === 0) setDragging(false);
    };
    // Files only: a text dragged to the message box is the browser's to insert.
    const over = (e: DragEvent) => {
      if (e.dataTransfer?.types.includes("Files")) e.preventDefault();
    };
    const drop = (e: DragEvent) => {
      depth = 0;
      setDragging(false);
      // Already taken by what they were dropped on, such as a folder of Files.
      if (e.defaultPrevented || !e.dataTransfer?.types.includes("Files")) return;
      e.preventDefault();
      if (e.dataTransfer.files.length) addPicked(e.dataTransfer.files);
    };
    window.addEventListener("dragenter", enter);
    window.addEventListener("dragleave", leave);
    window.addEventListener("dragover", over);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragenter", enter);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("dragover", over);
      window.removeEventListener("drop", drop);
    };
  }, [addPicked, attachments]);

  /** Nothing was changed in it: the same request would be asked twice. */
  const unchanged = (value: string, items: DraftItem[], given: RequestOptions) =>
    editing !== null &&
    value.trim() === editing.text.trim() &&
    sameFiles(items, editing.files) &&
    sameOptions(given, editing.options) &&
    nextModel === null;

  /**
   * Sends a message (or steers the request in progress), as the send button does, or starts a new
   * topic with it, as the choice beside that button does. Returns false
   * when it cannot leave as it is: nothing is cut or dropped without saying so.
   */
  const submitText = useCallback(
    (value: string, asNewTopic = false, privately: Private | null = null): boolean => {
      const l = latest.current;
      const text = value.trim();
      if (uploading !== null || replacing) return false;
      const changed = useUi.getState().editing;
      // As a new topic, it leaves the request in progress to go on by itself.
      const options = privately ? { ...l.options, private: privately } : l.options;
      if (l.busy && !changed && !asNewTopic && !options.private) {
        if (!onSteer || !text || excess(text, []).characters > 0) return false;
        onSteer(text);
        setText("");
        return true;
      }
      const { items } = l.draft;
      const over = overOf(text, items);
      if (!l.canSend) {
        if (onUnavailable && (text || items.length > 0)) onUnavailable();
        return false;
      }
      if (!onSend || (!text && items.length === 0) || over.characters || over.files) return false;
      const now = new Date();
      const files = items.map((i) => ({
        file: i.file,
        name: uploadName(i, now),
        label: i.label,
        sent: i.sent,
      }));
      if (changed) {
        // It stays here until it has left; then what was being written before is back.
        setReplacing(true);
        void onSend(withReferences(text, items, see), files, false, options, changed.id).then((sent) => {
          setReplacing(false);
          if (sent) setEditing(null);
        });
        return true;
      }
      setText("");
      setDraft(emptyDraft);
      setNewTopic(false);
      setOwn(null);
      void onSend(withReferences(text, items, see), files, l.newTopic || asNewTopic, options).then((sent) => {
        if (sent) return;
        // It did not leave: everything comes back, before what was written since.
        const since = latest.current;
        setText([text, since.text].filter(Boolean).join("\n\n"));
        setNewTopic(l.newTopic);
        setOwn(l.options);
        setDraft({
          keys: l.draft.keys + since.draft.keys,
          texts: l.draft.texts + since.draft.texts,
          images: l.draft.images + since.draft.images,
          items: [...items, ...since.draft.items.map((i) => ({ ...i, key: i.key + l.draft.keys }))],
        });
      });
      return true;
    },
    [onSend, onSteer, onUnavailable, overOf, replacing, see, setEditing, uploading],
  );

  /** What was said: sent at once in a conversation, otherwise left to read over. */
  const heard = (said: string) => {
    const before = latest.current.text.trimEnd();
    const value = before ? `${before} ${said}` : said;
    // Woken by the phrase: nobody has a hand on the keyboard, and the answer is read to them.
    const { byPhrase, setReadNext } = useUi.getState();
    setReadNext(byPhrase);
    if ((latest.current.conversation || byPhrase) && submitText(value)) return;
    setReadNext(false);
    setText(value);
  };
  const voice = useVoice(locale, heard, person);
  const { start: startVoice } = voice;
  const holdVoice = useHold(voice);
  const talking = voice.phase !== "idle";
  /** The person opened the pill: the keyboard follows it, then comes back here. */
  const [byPerson, setByPerson] = useState(false);

  // A conversation goes on: listen again once the answer was read.
  const lastRequest = useRef(listenRequest);
  useEffect(() => {
    if (listenRequest === lastRequest.current && !useUi.getState().listenOnceThere) return;
    useUi.setState({ listenOnceThere: false });
    lastRequest.current = listenRequest;
    queueMicrotask(() => {
      setByPerson(false);
      // Nobody presses anything between two answers: a silence sends what was said.
      startVoice({ pauses: true });
    });
  }, [listenRequest, startVoice]);

  const wasTalking = useRef(false);
  useEffect(() => {
    const el = input.current;
    if (wasTalking.current && !talking && el) {
      // What was said is at the end: the person goes on from there.
      if (byPerson) el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
      el.scrollTop = el.scrollHeight;
    }
    wasTalking.current = talking;
  }, [talking, byPerson]);

  const submit = (e?: FormEvent) => {
    e?.preventDefault();
    if (command) return pick(command);
    if (!talking && !same) submitText(text);
  };

  const empty = !text.trim() && draft.items.length === 0;
  const same = unchanged(text, draft.items, options);
  // While a message is changed, the one on screen may still be answered: its button is not here.
  const working = busy && !editing;
  // What is said while it works is part of the request in progress: it is given nothing.
  const given =
    !(working && own === null) && !sameOptions({ ...options, private: null, acceptAll: false }, NO_OPTIONS);
  // Accepted beforehand (ADR-0283): the conversation on screen, at once; or the one that the message starts.
  const here =
    editing || (newTopic && onTopic) || (options.private !== null && options.private !== secret?.how)
      ? null
      : accepting;
  // Others write in a conversation of a shared space: what is done there is accepted one by one.
  const accepts = here ? here.on : mayAccept && !together && options.acceptAll;
  const setAccepts = (on: boolean) => (here ? here.set(on) : setOption({ acceptAll: on }));
  const acceptOff = together || here?.shared ? ta("shared") : null;
  /** What would be kept for the next requests: in a conversation, what they turned on there too. */
  const keepable = { ...options, acceptAll: here ? here.on || usual.acceptAll : options.acceptAll };
  const blocked = !canSend && !onUnavailable;
  const over = working ? { ...excess(text.trim(), []), files: 0 } : overOf(text, draft.items);
  // Sent apart from what is on screen: only when something is, or the two would do the same.
  const sendApart =
    onTopic && !newTopic && !blocked && !empty && !editing ? () => void submitText(text, true) : undefined;
  // Privately, at once when something is written; else the next message will be.
  const sendPrivately =
    blocked || editing
      ? undefined
      : (how: Private) => {
          if (empty || problem) {
            setOptions((o) => ({ ...o, private: how, goal: false }));
            input.current?.focus();
          } else submitText(text, false, how);
        };
  const setOption = (option: Partial<RequestOptions>) => setOptions((o) => withOption(o, option));
  // The request at work, when there is one: what is chosen is for it, not for a message (ADR-0286).
  const hurries = working && own === null ? hurrying : null;
  const fast = hurries ? hurries.on : options.fast;
  const setFast = (on: boolean) => (hurries ? hurries.set(on) : setOption({ fast: on }));
  /** Why the message cannot be a goal now: nothing of a private conversation is kept, and turns are work done alone. */
  const goalOff = options.private ? tg("private") : together ? tg("space") : mayGoOn ? null : tg("role");
  const thinkingReason = (how: Thinking) => {
    const off = thinkingOff(choice.data, nextModel, how);
    return off && tk(`off.${off}`);
  };
  const known: Record<string, Omit<Command, "words"> | false> = {
    new: onTopic &&
      !editing && {
        title: tco("new.name"),
        about: tco("new.about"),
        icon: <IconMessagePlus size={18} aria-hidden="true" />,
        run: () => setNewTopic(true),
      },
    topic: !editing && {
      title: tco("topic.name"),
      about: tco("topic.about"),
      icon: <IconHistory size={18} aria-hidden="true" />,
      run: () => openPanel("requests"),
    },
    private: !editing && {
      title: tp("chip.with_memory"),
      about: tp("about.with_memory"),
      icon: <PrivateIcon how="with_memory" size={18} />,
      run: () => setOption({ private: "with_memory", goal: false }),
    },
    "private blank": !editing && {
      title: tp("chip.blank"),
      about: tp("about.blank"),
      icon: <PrivateIcon how="blank" size={18} />,
      run: () => setOption({ private: "blank", goal: false }),
    },
    deep: {
      title: t("research"),
      about: t("researchHint"),
      icon: <IconTelescope size={18} aria-hidden="true" />,
      off: mayResearch ? null : t("researchOff"),
      run: () => setOption({ research: true }),
    },
    fast: mayHurry && {
      title: tf("title"),
      about: tf(hurries ? "now" : "hint"),
      icon: <IconRun size={18} aria-hidden="true" />,
      run: () => setFast(true),
    },
    "fast off": mayHurry &&
      fast && {
        title: tf("remove"),
        about: tf("offAbout"),
        icon: <IconHourglass size={18} aria-hidden="true" />,
        run: () => setFast(false),
      },
    goal: goals &&
      !editing && {
        title: tg("title"),
        about: tg("hint"),
        icon: <IconTargetArrow size={18} aria-hidden="true" />,
        off: goalOff,
        run: () => setOption({ goal: true }),
      },
    "think deep": offersThinking(choice.data) && {
      title: tk("deep.chip"),
      about: tk("deep.about"),
      icon: <IconBulb size={18} aria-hidden="true" />,
      off: thinkingReason("deep"),
      run: () => setOption({ thinking: "deep" }),
    },
    "think quick": offersThinking(choice.data) && {
      title: tk("quick.chip"),
      about: tk("quick.about"),
      icon: <IconRocket size={18} aria-hidden="true" />,
      off: thinkingReason("quick"),
      run: () => setOption({ thinking: "quick" }),
    },
    check: checks && {
      title: tv("title"),
      about: tv("hint"),
      icon: <IconShieldCheck size={18} aria-hidden="true" />,
      run: () => setOption({ check: true }),
    },
    urgent: {
      title: tu("title"),
      about: tu(`hint.${urgent}`),
      icon: <IconBolt size={18} aria-hidden="true" />,
      off: urgent === "off" ? tu("hint.off") : null,
      run: () => setOption({ urgent: true }),
    },
    accept: mayAccept && {
      title: ta("title"),
      about: ta("hint"),
      icon: <IconChecks size={18} aria-hidden="true" />,
      off: acceptOff,
      run: () => setAccepts(true),
    },
    "accept off": mayAccept &&
      accepts && {
        title: ta("remove"),
        about: ta("offAbout"),
        icon: <IconShieldQuestion size={18} aria-hidden="true" />,
        run: () => setAccepts(false),
      },
    plain: !sameUsual(usual, NO_OPTIONS) && {
      title: tco("plain.name"),
      about: tco("plain.about"),
      icon: <IconRestore size={18} aria-hidden="true" />,
      run: () => setOptions((o) => ({ ...NO_OPTIONS, urgent: o.urgent, private: o.private })),
    },
    budget: {
      title: t("budget"),
      about: tco("budget.about"),
      icon: <IconCoins size={18} aria-hidden="true" />,
      run: () => setLimitsOpen(true),
    },
    model: {
      title: t("model"),
      about: tco("model.about"),
      icon: <IconCpu size={18} aria-hidden="true" />,
      off: choiceOff,
      run: () => setModelPicker(true),
    },
    attach: Boolean(attachments) && {
      title: t("attach"),
      about: tco("attach.about"),
      icon: <IconPaperclip size={18} aria-hidden="true" />,
      run: "files",
    },
    talk: talks && {
      title: tr("talk.title"),
      about: tr("talk.hint"),
      icon: <IconPhone size={18} aria-hidden="true" />,
      run: () => openTalk(true),
    },
    interpreter: interprets && {
      title: tr("interpreter.title"),
      about: tr("interpreter.hint"),
      icon: <IconLanguage size={18} aria-hidden="true" />,
      run: () => openInterpreter(true),
    },
    stop: working &&
      onStop !== undefined && {
        title: tco("stop.name"),
        about: tco("stop.about"),
        icon: <IconPlayerStopFilled size={18} aria-hidden="true" />,
        run: onStop,
      },
    help: {
      title: tco("help.name"),
      about: tco("help.about"),
      icon: <IconHelp size={18} aria-hidden="true" />,
      run: () => setText("/"),
    },
  };
  const commands = commandsOf("web").flatMap((words) => {
    const command = known[words];
    return command ? [{ words, ...command }] : [];
  });
  const fitting = talking || replacing || asWritten === text ? [] : matching(text, commands);
  const command = fitting.find((c) => c.words === pointed) ?? fitting.find((c) => !c.off) ?? fitting[0];
  const pick = (c: Command, rest = "") => {
    if (c.off) return;
    setText(rest);
    setPointed(null);
    input.current?.focus();
    if (c.run === "files") fileInput.current?.click();
    else c.run();
  };
  /** The arrows go round the list. */
  const point = (step: number) => {
    const at = command ? fitting.indexOf(command) : 0;
    setPointed(fitting[(at + step + fitting.length) % fitting.length]?.words ?? null);
  };
  const problem =
    over.files > 0
      ? t("attachments.tooMany", { max: MAX_ATTACHMENTS, over: over.files })
      : over.characters > 0
        ? t("tooLong", { max: MAX_CHARACTERS, over: over.characters })
        : null;

  // Toasts and the demo's note stay above the composer on narrow screens (globals.css).
  const bar = useCssSize("--composer-height", "offsetHeight");

  return (
    <div
      ref={within ? undefined : bar}
      className={
        within
          ? "composer-within"
          : "composer-bar pointer-events-none fixed end-[var(--to,0px)] start-[calc(var(--from,0px)+var(--aside,0px))] bottom-0 z-[4] flex flex-col items-center gap-2.5 bg-gradient-to-b from-transparent to-[var(--sky-foot)] to-35% px-5 pb-[max(16px,env(safe-area-inset-bottom))] pt-5 max-sm:px-3 low:px-[max(20px,var(--safe-side))] low:pb-[max(8px,env(safe-area-inset-bottom))] low:pt-2"
      }
    >
      {dragging && (
        <div className="pointer-events-none fixed inset-0 z-30 grid place-items-center bg-bg/70 backdrop-blur-sm">
          <div className="rounded-2xl border border-dashed border-accent px-8 py-6 text-accent">
            {t("drop")}
          </div>
        </div>
      )}
      {/* Always there, so that changes are announced. */}
      <span className="sr-only" role="status">
        {talking &&
          t(`voice.${voice.phase === "listening" ? "hint" : (voice.phase as "starting" | "transcribing")}`)}
      </span>
      {talking && (
        <div className="pointer-events-auto flex w-full max-w-[var(--column,680px)] flex-col items-center gap-2.5">
          {(text.trim() || voice.interim) && <LiveWords written={text.trim()} interim={voice.interim} />}
          <div className="flex w-full items-center justify-center gap-2.5">
            <VoicePill
              phase={voice.phase as Exclude<typeof voice.phase, "idle">}
              meter={voice.meter}
              focus={byPerson}
              onFinish={voice.finish}
              onCancel={voice.cancel}
            />
            {working && <StopButton onStop={onStop} stopping={stopping} />}
          </div>
          <VoiceTrouble voice={voice} className="w-full" />
        </div>
      )}
      <BrowserVoice toRead={voice.toRead} />
      {above}
      <form
        onSubmit={submit}
        data-guide="composer"
        onPaste={onPaste}
        // Kept while the pill takes its place: the text, the files and the cursor stay.
        hidden={talking}
        className="pointer-events-auto relative w-full max-w-[var(--column,680px)] rounded-[22px] border border-line bg-surface px-3 pb-2.5 pt-3.5 shadow-[var(--shadow)]"
      >
        {command && (
          <CommandMenu
            commands={fitting}
            current={command}
            onPoint={(c) => setPointed(c.words)}
            onPick={(c) => pick(c)}
          />
        )}
        <span className="sr-only" role="status">
          {text.startsWith("/") && asWritten !== text && tco("found", { count: fitting.length })}
        </span>
        {templates && (
          <AutomationTemplates
            onPick={(value) => {
              selectBlank.current = true;
              setText(value);
              setNewTopic(true);
              setTemplates(false);
            }}
            onClose={() => setTemplates(false)}
          />
        )}
        {(editing ||
          chosen ||
          (topic && !busy) ||
          (newTopic && onTopic) ||
          given ||
          accepts ||
          hurries?.on ||
          options.private ||
          secret ||
          audience) && (
          <div className="flex flex-wrap gap-1.5 px-2 pb-1.5">
            {!editing && !options.private && audience}
            {editing && <EditingChip onLeave={() => setEditing(null)} />}
            {options.private ? (
              <PrivateChip
                how={options.private}
                onLeave={() => setOptions((o) => ({ ...o, private: null }))}
              />
            ) : (
              secret && !newTopic && <PrivateChip {...secret} />
            )}
            {topic && !newTopic && !busy && !editing && (
              <TopicChip id={topic.id} title={topic.title} onLeave={topic.onLeave} />
            )}
            {newTopic && onTopic && !editing && <NewTopicChip onLeave={() => setNewTopic(false)} />}
            {chosen && <ModelChip active={chosen} />}
            {accepts && <AcceptChip onRemove={() => setAccepts(false)} />}
            {fast && (hurries || given) && <FastChip onRemove={() => setFast(false)} />}
            <RequestChips
              options={given ? options : NO_OPTIONS}
              onChange={setOptions}
              onEdit={() => setLimitsOpen(true)}
              thinkingLost={thinkingLost}
              onThinking={() => setThinkingOpen(true)}
            />
          </div>
        )}
        {draft.items.length > 0 && <span hidden data-holds-files="" />}
        {draft.items.length > 0 && (
          <Attachments
            items={draft.items}
            onRemove={(item) => {
              setDraft((d) => removeItem(d, item.key));
              input.current?.focus();
            }}
            onInsert={insert}
            insertProblem={insertProblem}
          />
        )}
        <Textarea
          ref={input}
          data-composer
          aria-label={t("label")}
          aria-describedby={editing ? "composer-editing" : undefined}
          placeholder={
            working && onSteer ? t(awaited ? "insteadPlaceholder" : "steerPlaceholder") : t("placeholder")
          }
          value={text}
          readOnly={replacing}
          onChange={(e) => {
            // Typing over the assistant stops it.
            if (speaker.speaking) speaker.stop();
            const value = e.currentTarget.value;
            setPointed(null);
            // A space after a command uses it, and what follows is the message.
            const said = taken(value, commands);
            if (said && !said.command.off) pick(said.command, said.rest);
            else setText(value);
          }}
          aria-autocomplete="list"
          aria-controls={command ? COMMANDS_ID : undefined}
          aria-activedescendant={command ? commandId(command) : undefined}
          onKeyDown={(e) => {
            if (command && !e.nativeEvent.isComposing) {
              const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
              const used = e.key === "Enter" || (e.key === "Tab" && !e.shiftKey);
              if (step) point(step);
              else if (used) pick(command);
              else if (e.key === "Escape") setAsWritten(text);
              if (step || used || e.key === "Escape") {
                e.preventDefault();
                e.stopPropagation();
                return;
              }
            }
            if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) submit();
            if (e.key === "Escape" && editing && !replacing) {
              // Only this: the answer under it stays as it is.
              e.stopPropagation();
              setEditing(null);
            }
          }}
          autosize
          minRows={low ? 1 : 2}
          maxRows={8}
          variant="unstyled"
          styles={{ input: { fontSize: 15, lineHeight: 1.5, paddingInline: 8 } }}
        />
        {editing && (
          <p id="composer-editing" className="m-0 px-2 pb-1.5 text-[11px] text-muted">
            {tm("editAbout")}
          </p>
        )}
        {uploading !== null && (
          <div className="flex items-center gap-2 px-2 pb-1" role="status">
            <Progress
              className="flex-1"
              size="xs"
              color="accent"
              value={Math.round(uploading * 100)}
              aria-label={t("uploading")}
            />
            <span className="text-[11px] text-muted">{t("uploading")}</span>
          </div>
        )}
        {problem && (
          <Notice role="alert" className="mx-2 mb-1.5">
            {problem}
          </Notice>
        )}
        {!talking && <VoiceTrouble voice={voice} className="mx-2 mb-1.5" />}
        <div className="flex items-center gap-1.5">
          {attachments && (
            <>
              <input
                ref={fileInput}
                type="file"
                multiple
                hidden
                onChange={(e) => {
                  if (e.currentTarget.files) addPicked(e.currentTarget.files);
                  e.currentTarget.value = "";
                }}
              />
              <Tooltip label={t("attach")}>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  size={35}
                  aria-label={t("attach")}
                  data-guide="attach"
                  onClick={() => fileInput.current?.click()}
                >
                  <IconPaperclip size={20} stroke={1.6} />
                </ActionIcon>
              </Tooltip>
            </>
          )}
          {/* Made again after the pill, or its tooltip would still be open. */}
          {!talking && (
            <Tooltip label={t("mic")}>
              <ActionIcon
                variant="subtle"
                color="gray"
                size={35}
                aria-label={t("mic")}
                data-guide="voice"
                {...holdVoice(() => setByPerson(true))}
              >
                <IconMicrophone size={20} stroke={1.6} />
              </ActionIcon>
            </Tooltip>
          )}
          {speaking && (
            <Tooltip label={t("stopReading")}>
              <ActionIcon
                variant="light"
                color="accent"
                size={35}
                aria-label={t("stopReading")}
                onClick={() => speaker.stop()}
              >
                <IconVolumeOff size={20} stroke={1.6} />
              </ActionIcon>
            </Tooltip>
          )}
          <Menu position="top-start" withinPortal opened={moreOpen} onChange={setMoreOpen}>
            {/* The tooltip wraps the target: the menu's own handlers reach the button. It stays
                hidden while the menu is open, which it would otherwise cover. */}
            <Tooltip label={t("more")} disabled={moreOpen}>
              <Menu.Target>
                <ActionIcon variant="subtle" color="gray" size={35} aria-label={t("more")}>
                  <IconPlus size={20} stroke={1.6} />
                </ActionIcon>
              </Menu.Target>
            </Tooltip>
            <Menu.Dropdown>
              {mayAccept && (
                <>
                  {/* On at any moment, also while a request works or waits: it is the conversation's, not the message's. */}
                  <MenuCheck
                    checked={accepts}
                    onChange={setAccepts}
                    closeMenuOnClick
                    icon={<IconChecks size={16} aria-hidden="true" />}
                    rightSection={<SwitchLook on={accepts} />}
                    disabled={acceptOff !== null}
                    data-reason-shown
                    data-testid="accept-all"
                  >
                    <span className="flex flex-col" data-explained>
                      <span>{ta("title")}</span>
                      <span className="max-w-[240px] text-[11px] text-muted">{acceptOff ?? ta("hint")}</span>
                    </span>
                  </MenuCheck>
                </>
              )}
              {mayHurry && (
                <MenuCheck
                  checked={fast}
                  onChange={setFast}
                  closeMenuOnClick
                  icon={<IconRun size={16} aria-hidden="true" />}
                  rightSection={<SwitchLook on={fast} />}
                  data-testid="fast"
                >
                  <span className="flex flex-col" data-explained>
                    <span>{tf("title")}</span>
                    <span className="max-w-[240px] text-[11px] text-muted">
                      {tf(hurries ? "now" : "hint")}
                    </span>
                  </span>
                </MenuCheck>
              )}
              {(mayAccept || mayHurry) && <Menu.Divider />}
              <Menu.Item
                leftSection={<IconTelescope size={16} aria-hidden="true" />}
                rightSection={options.research ? <IconCheck size={14} aria-hidden="true" /> : null}
                disabled={!mayResearch}
                // What it does, or why it is off, is written in the item, under its name.
                data-reason-shown
                onClick={() => setOption({ research: !options.research })}
              >
                <span className="flex flex-col" data-explained>
                  <span>{t("research")}</span>
                  <span className="max-w-[240px] text-[11px] text-muted">
                    {mayResearch ? t("researchHint") : t("researchOff")}
                  </span>
                </span>
              </Menu.Item>
              {goals && !editing && (
                <Menu.Item
                  leftSection={<IconTargetArrow size={16} aria-hidden="true" />}
                  rightSection={options.goal ? <IconCheck size={14} aria-hidden="true" /> : null}
                  disabled={goalOff !== null}
                  data-reason-shown
                  onClick={() => setOption({ goal: !options.goal })}
                >
                  <span className="flex flex-col" data-explained>
                    <span>{tg("title")}</span>
                    <span className="max-w-[240px] text-[11px] text-muted">{goalOff ?? tg("hint")}</span>
                  </span>
                </Menu.Item>
              )}
              {checks && (
                <Menu.Item
                  leftSection={<IconShieldCheck size={16} aria-hidden="true" />}
                  rightSection={options.check ? <IconCheck size={14} aria-hidden="true" /> : null}
                  onClick={() => setOption({ check: !options.check })}
                >
                  <span className="flex flex-col" data-explained>
                    <span>{tv("title")}</span>
                    <span className="max-w-[240px] text-[11px] text-muted">{tv("hint")}</span>
                  </span>
                </Menu.Item>
              )}
              {offersThinking(choice.data) && (
                <Menu.Item
                  leftSection={<IconBulb size={16} aria-hidden="true" />}
                  rightSection={options.thinking ? <IconCheck size={14} aria-hidden="true" /> : null}
                  disabled={thinkingClosed !== null}
                  data-reason-shown
                  onClick={() => setThinkingOpen(true)}
                >
                  <span className="flex flex-col" data-explained>
                    <span>{tk("title")}</span>
                    <span className="max-w-[240px] text-[11px] text-muted">
                      {thinkingClosed
                        ? tk(`off.${thinkingClosed}`)
                        : tk(`${options.thinking ?? "auto"}.name`)}
                    </span>
                  </span>
                </Menu.Item>
              )}
              <Menu.Item
                leftSection={<IconBolt size={16} aria-hidden="true" />}
                rightSection={options.urgent ? <IconCheck size={14} aria-hidden="true" /> : null}
                disabled={urgent === "off"}
                data-reason-shown
                onClick={() => setOptions((o) => ({ ...o, urgent: !o.urgent }))}
              >
                <span className="flex flex-col" data-explained>
                  <span>{tu("title")}</span>
                  <span className="max-w-[240px] text-[11px] text-muted">{tu(`hint.${urgent}`)}</span>
                </span>
              </Menu.Item>
              <Menu.Item
                leftSection={<IconCoins size={16} aria-hidden="true" />}
                rightSection={
                  options.budgetMicros !== null || options.minutes !== null ? (
                    <IconCheck size={14} aria-hidden="true" />
                  ) : null
                }
                onClick={() => setLimitsOpen(true)}
              >
                {t("budget")}
              </Menu.Item>
              <Menu.Item
                leftSection={<IconCpu size={16} aria-hidden="true" />}
                disabled={choiceOff !== null}
                // The reason is written in the item, under its name.
                data-reason-shown
                onClick={() => setModelPicker(true)}
              >
                <span className="flex flex-col" data-explained={choiceOff ? "" : undefined}>
                  <span>{t("model")}</span>
                  {choiceOff && <span className="max-w-[240px] text-[11px] text-muted">{choiceOff}</span>}
                </span>
              </Menu.Item>
              {!editing && !sameUsual(keepable, usual) && (
                <Menu.Item
                  leftSection={<IconPinned size={16} aria-hidden="true" />}
                  onClick={() => keepUsual(asUsual(keepable), { onSuccess: () => notify.saved(tus("kept")) })}
                >
                  <span className="flex flex-col" data-explained>
                    <span>{tus(sameUsual(keepable, NO_OPTIONS) ? "keepNone" : "keep")}</span>
                    <span className="max-w-[240px] text-[11px] text-muted">
                      {tus(
                        sameUsual(keepable, NO_OPTIONS)
                          ? "keepNoneHint"
                          : keepable.acceptAll
                            ? "keepAcceptHint"
                            : options.research
                              ? "keepResearchHint"
                              : "keepHint",
                      )}
                    </span>
                  </span>
                </Menu.Item>
              )}
              {talks && (
                <Menu.Item
                  leftSection={<IconPhone size={16} aria-hidden="true" />}
                  onClick={() => openTalk(true)}
                >
                  <span className="flex flex-col">
                    <span>{tr("talk.title")}</span>
                    <span className="max-w-[240px] text-[11px] text-muted">{tr("talk.hint")}</span>
                  </span>
                </Menu.Item>
              )}
              {interprets && (
                <Menu.Item
                  leftSection={<IconLanguage size={16} aria-hidden="true" />}
                  onClick={() => openInterpreter(true)}
                >
                  <span className="flex flex-col">
                    <span>{tr("interpreter.title")}</span>
                    <span className="max-w-[240px] text-[11px] text-muted">{tr("interpreter.hint")}</span>
                  </span>
                </Menu.Item>
              )}
            </Menu.Dropdown>
          </Menu>
          {onOpenRecent && <RecentRequests onOpen={onOpenRecent} />}
          <span className="ms-auto text-[11px] text-muted">
            <span className="hidden sm:inline low:hidden">
              {tco("tip")} · {t("sendHint")}
            </span>
          </span>
          {working ? (
            <>
              {onSteer && text.trim() && (
                <SendParts variant="light" onNewTopic={sendApart} onPrivate={sendPrivately}>
                  <DisabledReason reason={problem}>
                    <Tooltip label={t(awaited ? "instead" : "steer")} disabled={problem !== null}>
                      <ActionIcon
                        type="submit"
                        variant="light"
                        size={38}
                        radius={13}
                        aria-label={t(awaited ? "instead" : "steer")}
                        disabled={problem !== null}
                      >
                        <IconArrowUp size={20} stroke={1.8} />
                      </ActionIcon>
                    </Tooltip>
                  </DisabledReason>
                </SendParts>
              )}
              <StopButton onStop={onStop} stopping={stopping} />
            </>
          ) : (
            <SendParts onNewTopic={sendApart} onPrivate={sendPrivately}>
              <DisabledReason
                reason={
                  blocked
                    ? (unavailable ?? t("unavailable"))
                    : empty
                      ? t("empty")
                      : same
                        ? tc("nothingChanged")
                        : problem
                }
              >
                <ActionIcon
                  type="submit"
                  size={38}
                  radius={13}
                  aria-label={t("send")}
                  loading={replacing}
                  disabled={blocked || empty || same || problem !== null}
                >
                  <IconArrowUp size={20} stroke={1.8} />
                </ActionIcon>
              </DisabledReason>
            </SendParts>
          )}
        </div>
        {!canSend && (
          <p className="m-0 px-2 pt-1 text-[11px] text-muted">
            {unavailable ?? t("unavailable")}
            {onUnavailable && (
              <>
                {" "}
                <Anchor component="button" type="button" size="11px" onClick={onUnavailable}>
                  {t("connect")}
                </Anchor>
              </>
            )}
          </p>
        )}
      </form>
      {/* Out of the composer's form: its submit would reach the composer and send. */}
      <FormModal opened={limitsOpen} onClose={() => setLimitsOpen(false)} title={t("budgetTitle")} size="md">
        <RequestLimitsForm
          initial={options}
          onCancel={() => setLimitsOpen(false)}
          onSubmit={(l) => {
            setOptions((o) => ({ ...o, ...l }));
            setLimitsOpen(false);
            input.current?.focus();
          }}
        />
      </FormModal>
      <ThinkingPicker
        opened={thinkingOpen}
        onClose={() => {
          setThinkingOpen(false);
          input.current?.focus();
        }}
        value={options.thinking}
        onChange={(thinking) => setOptions((o) => ({ ...o, thinking }))}
        choice={choice.data}
        next={nextModel}
      />
      <ModelPicker place={place} />
    </div>
  );
}

/** The send button, and beside it the other ways to send, when there are some. */
function SendParts({
  variant = "filled",
  onNewTopic,
  onPrivate,
  children,
}: {
  variant?: "filled" | "light";
  onNewTopic?: () => void;
  onPrivate?: (how: Private) => void;
  children: ReactNode;
}) {
  const t = useTranslations("composer");
  const [open, setOpen] = useState(false);
  const tp = useTranslations("private");
  if (!onNewTopic && !onPrivate) return children;
  return (
    <div className="send-parts" data-variant={variant}>
      {children}
      <Menu position="top-end" withinPortal width="max-content" opened={open} onChange={setOpen}>
        <Tooltip label={t("sendMore")} disabled={open}>
          <Menu.Target>
            <ActionIcon variant={variant} size={38} radius={13} aria-label={t("sendMore")}>
              <IconChevronDown size={16} stroke={1.8} aria-hidden="true" />
            </ActionIcon>
          </Menu.Target>
        </Tooltip>
        <Menu.Dropdown>
          {onNewTopic && (
            <Menu.Item leftSection={<IconMessagePlus size={16} aria-hidden="true" />} onClick={onNewTopic}>
              {t("sendApart")}
            </Menu.Item>
          )}
          {onPrivate &&
            (["with_memory", "blank"] as const).map((how) => (
              <Menu.Item key={how} leftSection={<PrivateIcon how={how} />} onClick={() => onPrivate(how)}>
                {/* The longest title makes the width, on its one line; what it means goes under it, no wider. */}
                <span
                  className="flex max-w-[calc(100vw-90px)] flex-col gap-0.5 sm:w-max sm:min-w-[340px]"
                  data-explained
                >
                  <span className="sm:whitespace-nowrap">{tp(`send.${how}`)}</span>
                  <span className="text-[11px] text-muted sm:w-0 sm:min-w-full">{tp(`about.${how}`)}</span>
                </span>
              </Menu.Item>
            ))}
        </Menu.Dropdown>
      </Menu>
    </div>
  );
}

function StopButton({ onStop, stopping }: { onStop?: () => void; stopping: boolean }) {
  const t = useTranslations("composer");
  return (
    <Tooltip label={t(stopping ? "stopping" : "stop")}>
      <ActionIcon
        size={38}
        radius={13}
        aria-label={t(stopping ? "stopping" : "stop")}
        loading={stopping}
        onClick={onStop}
      >
        <IconPlayerStopFilled size={18} />
      </ActionIcon>
    </Tooltip>
  );
}

/** The look of a switch in an item of the menu, which is what is pressed and read. */
function SwitchLook({ on }: { on: boolean }) {
  return (
    <Switch
      component="span"
      size="xs"
      checked={on}
      readOnly
      tabIndex={-1}
      aria-hidden="true"
      className="pointer-events-none"
    />
  );
}
