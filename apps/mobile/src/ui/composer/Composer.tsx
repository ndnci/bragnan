/**
 * Where the person writes: the words, what goes with them, and under them the tools of the web's
 * composer, each where it is there, so that the hand finds them on both: files, the microphone, the +
 * (deep research, the budget, the model), the last requests, and at the end what comes next. The voice
 * takes its place while it listens.
 */
import { useState, type ComponentRef, type ReactNode, type Ref, type RefObject } from "react";
import { Alert, Pressable, StyleSheet, View, type HostInstance } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import {
  addFiles,
  addText,
  excess,
  insertAt,
  MAX_ATTACHMENTS,
  MAX_CHARACTERS,
  pastedBetween,
  removeItem,
  withReferences,
  type DraftItem,
} from "@bragnan/client/draft";
import { matching, taken } from "@bragnan/client/commands";
import type { Accepting } from "@/accepting";
import type { Hurrying } from "@/hurrying";
import type { Opened } from "@/board";
import { forget, pickFiles, pickPhotos, scanPages, takePicture, textFile, type PhoneFile } from "@/attach";
import { stopSpeaking, useSpeaking } from "@/speaker";
import type { Voice } from "@/voice";
import { MenuSheet } from "../AnswerMenu";
import { Icon, type IconName } from "../icons";
import { Note, Notice } from "../kit";
import { usePrivateTime, WAYS, type Private } from "../PrivateTalk";
import { mix, useTheme } from "../theme";
import { Attachments } from "./Attachments";
import { Commands, useCommands, type Command } from "./Commands";
import { MessageChips } from "./Chips";
import {
  emptyMessage,
  unchanged,
  useAccepts,
  useHurries,
  useUsual,
  type Change,
  type Message,
} from "./message";
import { More, type Pane } from "./More";
import { Recent } from "./Recent";
import { VoiceKept } from "./VoiceKept";
import { VoicePill } from "./VoicePill";
import { TextInput } from "@/ui/Text";

export function Composer({
  ref,
  input,
  message,
  onChange,
  onSend,
  onStop,
  apart,
  onAlone,
  busy: answering,
  awaited,
  stopping,
  sending,
  uploading,
  told,
  error,
  voice,
  onTalk,
  onOpen,
  pane,
  onPane: setPane,
  together = false,
  accepting,
  hurrying,
}: {
  ref?: Ref<HostInstance>;
  input: RefObject<ComponentRef<typeof TextInput> | null>;
  message: Message;
  onChange: Change;
  onSend: () => void;
  onStop: () => void;
  /** The other ways to send; nothing while a message is changed. `apart`: there is a conversation to leave; `begin`: it
   *  starts there, and sends nothing of what is written. */
  apart: boolean;
  onAlone?: (way: OtherWay, begin?: boolean) => void;
  /** A request is on screen and works: what is written adds to it. */
  busy: boolean;
  /** It waits for the person: what is written answers it, and what waits is not done. */
  awaited: boolean;
  stopping: boolean;
  sending: boolean;
  /** How much of the files is uploaded, 0 to 1; null when none is on its way. */
  uploading: number | null;
  /** What became of what was added to the request, and why the last thing asked did not work. */
  told: string | null;
  error: string | null;
  voice: Voice;
  /** `conversation`: what is said is sent, the answer is read aloud, and it listens again. */
  onTalk: (conversation: boolean) => void;
  /** One of the last requests, to see again. */
  onOpen: (request: Opened) => void;
  /** What is open of the +: a request that failed opens its list of models. */
  pane: Pane | null;
  onPane: (pane: Pane | null) => void;
  /** Everybody in a shared space reads it. */
  together?: boolean;
  /** Whether what is done in the conversation on screen is accepted beforehand (ADR-0283). */
  accepting: Accepting | null;
  /** The request at work, which can be asked for a quick answer (ADR-0286). */
  hurrying: Hurrying | null;
}) {
  const t = useTranslations("chat");
  const tc = useTranslations("common");
  const ts = useTranslations("shared.composer");
  const tm = useTranslations("shared.message");
  const format = useFormatter();
  const usual = useUsual();
  const theme = useTheme();
  const speaking = useSpeaking();
  const [recent, setRecent] = useState(false);
  const [cursor, setCursor] = useState({ start: 0, end: 0 });
  /** Something to tell the person, until they write again. */
  const [note, setNote] = useState<string | null>(null);
  const { text, draft, edits } = message;
  const accepts = useAccepts(message, onChange, accepting, together);
  const hurries = useHurries(message, onChange, hurrying);
  // While a message is changed, what is written is that message, whatever is being answered.
  const busy = answering && !edits;
  const scanWords = {
    taken: (pages: number) => t("scanTaken", { count: pages }),
    another: t("scanAnother"),
    done: t("scanDone"),
    name: t("scanName", { date: format.dateTime(new Date(), { dateStyle: "medium" }) }),
  };
  const others = (soft?: boolean) =>
    onAlone && (
      <OtherWays apart={apart} empty={empty} soft={soft} disabled={sending || !!problem} onPick={onAlone} />
    );
  const see = (name: string) => ts("attachments.see", { name });

  const add = async (pick: () => Promise<PhoneFile[] | null>) => {
    setNote(null);
    try {
      const files = await pick();
      if (!files) return setNote(t("cameraDenied"));
      onChange((m) => ({ ...m, draft: addFiles(m.draft, files, null) }));
    } catch (e) {
      setNote(e instanceof Error ? e.message : String(e));
    }
  };
  const commands = useCommands({
    message,
    onChange,
    accepts,
    hurries,
    apart,
    working: busy,
    together,
    onAlone: onAlone && ((way) => onAlone(way, true)),
    onPane: setPane,
    onRecent: () => setRecent(true),
    onStop,
  });
  const pick = (command: Command, rest = "") => {
    if (command.off) return;
    onChange((m) => ({ ...m, text: rest }));
    command.run();
  };
  const write = (value: string) => {
    setNote(null);
    // A space after a command uses it, and what follows is the message.
    const said = taken(value, commands);
    if (said && !said.command.off) return pick(said.command, said.rest);
    // Typing over the assistant stops it.
    if (speaking) stopSpeaking();
    const pasted = pastedBetween(text, value);
    if (!pasted) return onChange((m) => ({ ...m, text: value }));
    const label = (n: number) => ts("attachments.pastedText", { n });
    const kept = addText(draft, pasted.text, label, textFile);
    onChange((m) => ({ ...m, text: pasted.rest, draft: kept }));
  };
  const remove = (item: DraftItem<PhoneFile>) => {
    forget([item.file]);
    onChange((m) => ({ ...m, draft: removeItem(m.draft, item.key) }));
  };
  /** A pasted text is nowhere else: it goes once the person is sure. */
  const sure = (item: DraftItem<PhoneFile>) =>
    Alert.alert(ts("attachments.removeTitle"), ts("attachments.removeBody", { name: item.label }), [
      { text: tc("cancel"), style: "cancel" },
      { text: ts("attachments.remove"), style: "destructive", onPress: () => remove(item) },
    ]);
  /** A pasted text goes back in the message, where the cursor is. */
  const insert = (item: DraftItem<PhoneFile>) => {
    const words = item.text ?? "";
    const others = removeItem(draft, item.key);
    if (excess(withReferences(text + words, others.items, see), []).characters > 0)
      return setNote(ts("attachments.insertTooLong", { max: MAX_CHARACTERS }));
    forget([item.file]);
    const whole = insertAt(text, words, cursor.start, cursor.end).text;
    onChange((m) => ({ ...m, text: whole, draft: others }));
  };

  const over = busy
    ? { ...excess(text.trim(), []), files: 0 }
    : excess(withReferences(text, draft.items, see), draft.items);
  const problem =
    over.files > 0
      ? ts("attachments.tooMany", { max: MAX_ATTACHMENTS, over: over.files })
      : over.characters > 0
        ? ts("tooLong", { max: MAX_CHARACTERS, over: over.characters })
        : null;
  // While it works, only words can be added to it.
  const empty = !text.trim() && (busy || draft.items.length === 0);
  const same = unchanged(message);
  const talking = voice.phase !== "idle";
  const wrong = problem ?? error;
  const fitting = talking || sending ? [] : matching(text, commands);
  const said = wrong ?? voice.note ?? note ?? told;

  return (
    <View
      ref={ref}
      collapsable={false}
      style={[styles.box, { backgroundColor: theme.surface, borderColor: theme.line }]}
    >
      {fitting.length > 0 && <Commands commands={fitting} onPick={pick} />}
      {/* What is said while it works is part of the request in progress: it is given nothing. */}
      {(accepts.on || (hurries.now && hurries.on) || !(busy && message.options === usual)) && (
        <MessageChips
          message={busy && message.options === usual ? emptyMessage : message}
          onChange={onChange}
          onOpen={setPane}
          accepts={accepts}
          hurries={hurries}
        />
      )}
      {draft.items.length > 0 && (
        <Attachments
          items={draft.items}
          onRemove={(item) => (item.text === undefined ? remove(item) : sure(item))}
          onInsert={insert}
        />
      )}
      {talking ? (
        <VoicePill voice={voice} written={text} />
      ) : (
        <TextInput
          ref={input}
          accessibilityLabel={t("placeholder")}
          placeholder={busy ? ts(awaited ? "insteadPlaceholder" : "steerPlaceholder") : t("placeholder")}
          placeholderTextColor={theme.muted}
          value={text}
          onChangeText={write}
          onSelectionChange={(e) => setCursor(e.nativeEvent.selection)}
          multiline
          editable={!sending}
          style={[styles.input, { color: theme.text }]}
        />
      )}
      {edits && !talking && (
        <View style={styles.note}>
          <Note>{tm("editAbout")}</Note>
        </View>
      )}
      {uploading !== null && (
        <View
          accessible
          accessibilityRole="progressbar"
          accessibilityLabel={ts("uploading")}
          accessibilityValue={{ min: 0, max: 100, now: Math.round(uploading * 100) }}
          style={styles.upload}
        >
          <View style={[styles.track, { backgroundColor: theme.line }]}>
            <View
              style={[
                styles.done,
                { backgroundColor: theme.accent, width: `${Math.round(uploading * 100)}%` },
              ]}
            />
          </View>
          <Note>{ts("uploading")}</Note>
        </View>
      )}
      {voice.kept && (
        <View style={styles.note}>
          <VoiceKept kept={voice.kept} />
        </View>
      )}
      {said && (
        <View style={styles.note}>
          {wrong ? (
            <Notice tone="danger">{said}</Notice>
          ) : (
            <Note tone={said === told ? "ok" : undefined}>{said}</Note>
          )}
        </View>
      )}
      {!talking && (
        <View style={styles.tools}>
          <Tool icon="attach" label={ts("attach")} disabled={sending} onPress={() => setPane("attach")} />
          <Tool
            icon="mic"
            label={t("mic")}
            disabled={sending}
            onPress={() => {
              if (voice.able) return onTalk(false);
              input.current?.focus();
              setNote(t("dictate"));
            }}
          />
          {speaking && <Tool icon="quiet" label={ts("stopReading")} on onPress={stopSpeaking} />}
          <Tool icon="plus" label={ts("more")} disabled={sending} onPress={() => setPane("more")} />
          <Tool icon="history" label={ts("recent.open")} onPress={() => setRecent(true)} />
          <View style={styles.fill} />
          {busy ? (
            <>
              {!empty && (
                <Main
                  icon="send"
                  label={ts(awaited ? "instead" : "steer")}
                  soft
                  busy={sending}
                  off={!!problem}
                  onPress={onSend}
                >
                  {others(true)}
                </Main>
              )}
              <Main
                icon="stop"
                label={stopping ? ts("stopping") : t("stop")}
                busy={stopping}
                onPress={onStop}
              />
            </>
          ) : empty && voice.able ? (
            <Main icon="talk" label={t("voiceMode")} onPress={() => onTalk(true)}>
              {others()}
            </Main>
          ) : (
            <Main
              icon="send"
              label={t("send")}
              busy={sending}
              off={empty || same || !!problem}
              onPress={onSend}
            >
              {others()}
            </Main>
          )}
        </View>
      )}
      <More
        pane={pane}
        onPane={setPane}
        message={message}
        together={together}
        onChange={onChange}
        accepts={accepts}
        hurries={hurries}
        kept={accepting && !edits ? accepting.on || usual.acceptAll : message.options.acceptAll}
        onPhotos={() => void add(pickPhotos)}
        onCamera={() => void add(takePicture)}
        onScan={() => void add(() => scanPages(scanWords))}
        onFiles={() => void add(pickFiles)}
      />
      <Recent open={recent} onClose={() => setRecent(false)} onOpen={onOpen} />
    </View>
  );
}

/** A conversation of its own, or a private one (ADR-0118). */
export type OtherWay = "apart" | Private;

interface Press {
  icon: IconName;
  label: string;
  busy?: boolean;
  onPress: () => void;
}

/** A tool of the row under the words. */
function Tool({ icon, label, on, busy, disabled, onPress }: Press & { on?: boolean; disabled?: boolean }) {
  const theme = useTheme();
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ disabled: !!disabled, busy: !!busy }}
      disabled={disabled}
      onPress={onPress}
      style={({ pressed }) => [
        styles.key,
        styles.tool,
        { backgroundColor: pressed ? theme.bg : "transparent", opacity: disabled ? 0.4 : 1 },
      ]}
    >
      <Icon name={icon} size={22} color={on ? theme.accent : theme.muted} />
    </Pressable>
  );
}

/** What comes to hand now: send, stop, or talk; `soft` beside the one that matters more. */
function Main({
  icon,
  label,
  busy,
  off,
  soft,
  onPress,
  children,
}: Press & {
  off?: boolean;
  soft?: boolean;
  /** Its arrow, for the other ways. */
  children?: ReactNode;
}) {
  const theme = useTheme();
  const back = off ? theme.bg : soft ? mix(theme.accent, theme.surface, 0.16) : theme.accent;
  const front = off ? theme.muted : soft ? theme.accent : theme.accentText;
  const button = (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ disabled: !!off || !!busy, busy: !!busy }}
      disabled={off || busy}
      onPress={onPress}
      style={({ pressed }) => [
        styles.key,
        !!children && styles.withArrow,
        {
          backgroundColor: back,
          opacity: busy ? 0.5 : pressed ? 0.8 : 1,
          transform: [{ scale: pressed && !children ? 0.94 : 1 }],
        },
      ]}
    >
      <Icon name={icon} size={21} color={front} />
    </Pressable>
  );
  if (!children) return button;
  return (
    <View style={styles.parts}>
      {button}
      {children}
    </View>
  );
}

/** The arrow of the button that sends: as a topic of its own, or privately, with what each means. */
function OtherWays({
  apart,
  empty,
  soft,
  disabled,
  onPick,
}: {
  apart: boolean;
  /** Nothing is written yet: it starts the conversation, and sends nothing. */
  empty: boolean;
  soft?: boolean;
  disabled: boolean;
  onPick: (way: OtherWay) => void;
}) {
  const t = useTranslations("shared.composer");
  const tp = useTranslations("private");
  const ts = useTranslations("shared.privately");
  const theme = useTheme();
  const time = usePrivateTime();
  const [open, setOpen] = useState(false);
  const front = soft ? theme.accent : theme.accentText;
  return (
    <>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t("sendMore")}
        accessibilityState={{ disabled, expanded: open }}
        disabled={disabled}
        onPress={() => setOpen(true)}
        style={({ pressed }) => [
          styles.key,
          styles.arrow,
          {
            backgroundColor: soft ? mix(theme.accent, theme.surface, 0.16) : theme.accent,
            borderStartColor: front + "73",
            opacity: disabled ? 0.5 : pressed ? 0.8 : 1,
          },
        ]}
      >
        <Icon name="down" size={16} color={front} width={2} />
      </Pressable>
      <MenuSheet<OtherWay>
        open={open}
        title={t("sendMore")}
        groups={[
          ...(apart && !empty
            ? [{ answers: [{ value: "apart" as const, icon: "plus" as const, name: t("sendApart") }] }]
            : []),
          {
            title: tp("start"),
            about: [time && tp("goes", { time }), tp("limits")].filter(Boolean).join(" "),
            answers: WAYS.map((how) => ({
              value: how,
              icon: how === "blank" ? ("ghost" as const) : ("spy" as const),
              name: empty ? tp(`chip.${how}`) : ts(how),
              about: tp(`about.${how}`),
            })),
          },
        ]}
        onClose={() => setOpen(false)}
        onPick={onPick}
      />
    </>
  );
}

const styles = StyleSheet.create({
  parts: { flexDirection: "row" },
  withArrow: { borderStartEndRadius: 4, borderEndEndRadius: 4 },
  arrow: {
    width: 28,
    borderStartWidth: 1,
    borderStartStartRadius: 4,
    borderEndStartRadius: 4,
  },
  box: {
    borderWidth: 1,
    borderRadius: 26,
    paddingHorizontal: 8,
    paddingTop: 8,
    paddingBottom: 7,
    gap: 4,
    shadowColor: "#1b1040",
    shadowOpacity: 0.18,
    shadowRadius: 18,
    shadowOffset: { width: 0, height: 6 },
    elevation: 6,
  },
  input: {
    minHeight: 50,
    maxHeight: 150,
    fontSize: 16,
    lineHeight: 21,
    paddingHorizontal: 9,
    paddingTop: 5,
    paddingBottom: 3,
    textAlignVertical: "top",
  },
  note: { paddingHorizontal: 9, paddingBottom: 2 },
  upload: { paddingHorizontal: 9, gap: 5 },
  track: { height: 4, borderRadius: 2, overflow: "hidden" },
  done: { height: 4, borderRadius: 2 },
  tools: { flexDirection: "row", alignItems: "center", gap: 3 },
  fill: { flex: 1 },
  key: { width: 42, height: 42, borderRadius: 14, alignItems: "center", justifyContent: "center" },
  // On the narrowest phones, with everything there at once.
  tool: { flexShrink: 1, minWidth: 32 },
});
