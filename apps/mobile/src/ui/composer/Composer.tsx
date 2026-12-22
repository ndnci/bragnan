/**
 * Where the person writes: the words, what goes with them, and under them the tools of the web's
 * composer (files, deep research, the model, the budget, the voice). The voice takes its place while
 * it listens.
 */
import { useState, type ComponentRef, type Ref, type RefObject } from "react";
import { Alert, Pressable, StyleSheet, Text, TextInput, View, type HostInstance } from "react-native";
import { useTranslations } from "use-intl";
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
import { forget, pickFiles, pickPhotos, takePicture, textFile, type PhoneFile } from "@/attach";
import { stopSpeaking, useSpeaking } from "@/speaker";
import type { Voice } from "@/voice";
import { Icon, type IconName } from "../icons";
import { Note } from "../kit";
import { useTheme } from "../theme";
import { Attachments } from "./Attachments";
import { MessageChips } from "./Chips";
import { useMayResearch, type Change, type Message } from "./message";
import { More, type Pane } from "./More";
import { VoicePill } from "./VoicePill";

export function Composer({
  ref,
  input,
  message,
  onChange,
  onSend,
  onStop,
  busy,
  stopping,
  sending,
  uploading,
  told,
  error,
  voice,
  onTalk,
}: {
  ref?: Ref<HostInstance>;
  input: RefObject<ComponentRef<typeof TextInput> | null>;
  message: Message;
  onChange: Change;
  onSend: () => void;
  onStop: () => void;
  /** A request is on screen and works: what is written adds to it. */
  busy: boolean;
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
}) {
  const t = useTranslations("chat");
  const tc = useTranslations("common");
  const ts = useTranslations("shared.composer");
  const theme = useTheme();
  const speaking = useSpeaking();
  const mayResearch = useMayResearch();
  const [pane, setPane] = useState<Pane | null>(null);
  const [cursor, setCursor] = useState({ start: 0, end: 0 });
  /** Something to tell the person, until they write again. */
  const [note, setNote] = useState<string | null>(null);
  const { text, draft, options } = message;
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
  const write = (value: string) => {
    setNote(null);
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
  const talking = voice.phase !== "idle";
  const wrong = problem ?? error;
  const said = wrong ?? voice.note ?? note ?? told;
  const stop = {
    icon: "stop" as const,
    label: stopping ? ts("stopping") : t("stop"),
    busy: stopping,
    onPress: onStop,
  };

  return (
    <View
      ref={ref}
      collapsable={false}
      style={[styles.box, { backgroundColor: theme.surface, borderColor: theme.line }]}
    >
      <MessageChips message={message} onChange={onChange} onOpen={setPane} />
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
          placeholder={busy ? ts("steerPlaceholder") : t("placeholder")}
          placeholderTextColor={theme.muted}
          value={text}
          onChangeText={write}
          onSelectionChange={(e) => setCursor(e.nativeEvent.selection)}
          multiline
          editable={!sending}
          style={[styles.input, { color: theme.text }]}
        />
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
      {said && (
        <View style={styles.note}>
          <Note tone={wrong ? "danger" : said === told ? "ok" : undefined}>{said}</Note>
        </View>
      )}
      {!talking && (
        <View style={styles.tools}>
          <Tool icon="plus" label={t("add")} disabled={sending} onPress={() => setPane("more")} />
          <Research
            on={options.research}
            onPress={() => {
              // Off for their role: the list says so.
              if (!mayResearch) return setPane("more");
              onChange((m) => ({ ...m, options: { ...m.options, research: !m.options.research } }));
            }}
          />
          {speaking && <Tool icon="quiet" label={ts("stopReading")} on onPress={stopSpeaking} />}
          <View style={styles.fill} />
          {busy && !empty && <Tool {...stop} disabled={stopping} />}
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
          {busy && empty ? (
            <Main {...stop} />
          ) : empty && voice.able ? (
            <Main icon="talk" label={t("voiceMode")} onPress={() => onTalk(true)} />
          ) : (
            <Main
              icon="send"
              label={busy ? ts("steer") : t("send")}
              busy={sending}
              off={empty || !!problem}
              onPress={onSend}
            />
          )}
        </View>
      )}
      <More
        pane={pane}
        onPane={setPane}
        message={message}
        onChange={onChange}
        onPhotos={() => void add(pickPhotos)}
        onCamera={() => void add(takePicture)}
        onFiles={() => void add(pickFiles)}
      />
    </View>
  );
}

/** Deep research: an icon while it is off, and its name once it is on. */
function Research({ on, onPress }: { on: boolean; onPress: () => void }) {
  const label = useTranslations("shared.composer")("research");
  const theme = useTheme();
  if (!on) return <Tool icon="research" label={label} onPress={onPress} />;
  return (
    <Pressable
      accessibilityRole="switch"
      accessibilityState={{ checked: true }}
      accessibilityLabel={label}
      onPress={onPress}
      hitSlop={4}
      style={[styles.research, { borderColor: theme.accent }]}
    >
      <Icon name="research" size={18} color={theme.accent} />
      <Text numberOfLines={1} style={[styles.name, { color: theme.accent }]}>
        {label}
      </Text>
      <Icon name="close" size={14} color={theme.accent} />
    </Pressable>
  );
}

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
        styles.round,
        { backgroundColor: pressed ? theme.bg : "transparent", opacity: disabled ? 0.4 : 1 },
      ]}
    >
      <Icon name={icon} size={22} color={on ? theme.accent : theme.muted} />
    </Pressable>
  );
}

/** What comes to hand now: send, stop, or talk. */
function Main({ icon, label, busy, off, onPress }: Press & { off?: boolean }) {
  const theme = useTheme();
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ disabled: !!off || !!busy, busy: !!busy }}
      disabled={off || busy}
      onPress={onPress}
      style={({ pressed }) => [
        styles.round,
        {
          backgroundColor: off ? theme.bg : theme.accent,
          opacity: busy ? 0.5 : pressed ? 0.8 : 1,
          transform: [{ scale: pressed ? 0.94 : 1 }],
        },
      ]}
    >
      <Icon name={icon} size={21} color={off ? theme.muted : theme.accentText} />
    </Pressable>
  );
}

const styles = StyleSheet.create({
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
  tools: { flexDirection: "row", alignItems: "center", gap: 2 },
  fill: { flex: 1 },
  round: { width: 42, height: 42, borderRadius: 21, alignItems: "center", justifyContent: "center" },
  research: {
    flexShrink: 1,
    minHeight: 34,
    flexDirection: "row",
    alignItems: "center",
    gap: 6,
    borderWidth: 1,
    borderRadius: 17,
    paddingHorizontal: 11,
  },
  name: { flexShrink: 1, fontSize: 13, fontWeight: "600" },
});
