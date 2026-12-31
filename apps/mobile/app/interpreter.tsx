/**
 * Two people, two languages, one phone (ADR-0201): each speaks on their side, and hears and reads the other in their
 * own language. The phone lies between them, the other person's side turned round.
 */
import { useCallback, useEffect, useRef, useState, type ComponentRef } from "react";
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, View } from "react-native";
import { Stack } from "expo-router";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useLocale, useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { applyEvent, emptyRun, follow, isTerminal } from "@bragnan/client";
import {
  LANGUAGES,
  MAX_CHARACTERS,
  other,
  ownName,
  pairFrom,
  readBy,
  speechTag,
  withLanguage,
  type Line,
  type Pair,
  type Side,
} from "@bragnan/client/interpreter";
import { choose, useChoices } from "@/phone";
import { NoVoice, say as readAloud, stopSpeaking, useSpeaking } from "@/speaker";
import { useApi, useApp } from "@/state";
import { VoiceKept } from "@/ui/composer/VoiceKept";
import { VoicePill } from "@/ui/composer/VoicePill";
import { useFailure } from "@/ui/failure";
import { Icon } from "@/ui/icons";
import { Button, Field, Note, Notice, Row, Toggle } from "@/ui/kit";
import { PickList } from "@/ui/Pick";
import { Sheet } from "@/ui/Sheet";
import { Text } from "@/ui/Text";
import { mix, useTheme } from "@/ui/theme";
import { useVoiceChoices, VoiceFirst } from "@/ui/VoiceFirst";
import { useVoice } from "@/voice";

/** What somebody said, on its way. */
type Said = { side: Side; pair: Pair; said: string };
type Open = { what: "language" | "type"; side: Side } | { what: "ways" };

/** A language in its own name, or in English for one this phone cannot name: nobody else reads it. */
const nameOf = (code: string) => LANGUAGES.find((l) => l.code === code)?.name ?? code;

/** Every language, by its own name, with the English one: this phone has no names in other languages. */
const OPTIONS = LANGUAGES.map((l) => ({
  value: l.code,
  label: l.own ?? l.name,
  note: l.own && l.name,
})).sort((a, b) => a.label.localeCompare(b.label));

export default function Interpreter() {
  const t = useTranslations("shared.interpreter");
  const tc = useTranslations("chat");
  const tp = useTranslations("pick");
  const locale = useLocale();
  const theme = useTheme();
  const insets = useSafeAreaInsets();
  const api = useApi();
  const failure = useFailure();
  const { session, instance, streaming } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const settings = useVoiceChoices().data;
  const kept = useChoices()?.interpreter;
  const pair = pairFrom(kept?.pair, locale);
  const aloud = kept?.aloud ?? true;
  const turns = kept?.turns ?? false;
  const across = kept?.across ?? true;
  const keep = (change: Partial<{ pair: Pair; aloud: boolean; turns: boolean; across: boolean }>) =>
    void choose({ interpreter: { pair, aloud, turns, across, ...change } });

  const [lines, setLines] = useState<Line[]>([]);
  /** The words of the last line, as they come. */
  const [coming, setComing] = useState("");
  const [failed, setFailed] = useState<(Said & { why: string }) | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [listened, setListened] = useState<Side>(0);
  const [open, setOpen] = useState<Open | null>(null);
  const [typed, setTyped] = useState("");
  const said = useRef<Said | null>(null);
  /** What was said before is understood with it. A conversation that is gone is begun again. */
  const conversation = useRef<string | null>(null);
  const gone = useRef(new AbortController());

  const ask = useMutation({
    mutationFn: ({ side, pair, said }: Said) =>
      unwrap(
        api.POST("/api/v1/voice/interpret", {
          body: {
            text: said,
            from: pair[side],
            to: pair[other(side)],
            conversation_id: conversation.current,
          },
        }),
      ),
    onSuccess: ({ run }, { side, pair, said }) => {
      conversation.current = run.conversation_id;
      const line = { run: run.id, side, pair, said, interpreted: null };
      setLines((all) => [...all, line]);
      followLine(line);
    },
    onError: (e, what) => {
      conversation.current = null;
      setFailed({ ...what, why: failure(e) });
    },
  });
  const working = ask.isPending || lines.at(-1)?.interpreted === null;

  const say = (what: Said) => {
    if (!what.said.trim()) return;
    stopSpeaking();
    setFailed(null);
    setNote(null);
    setComing("");
    ask.mutate(what);
  };
  const voice = useVoice(settings?.mode ?? "system", settings?.system_told ?? false, session, (words) => {
    if (words && said.current) say({ ...said.current, said: words });
  });
  const listen = (side: Side) => {
    said.current = { side, pair, said: "" };
    setListened(side);
    setNote(null);
    voice.start({ pauses: true, language: speechTag(pair[side]) });
  };

  /** Reads what a side has of a line. False when it was stopped, or could not be read. */
  const read = async (text: string, code: string): Promise<boolean> => {
    if (!session) return false;
    setNote(null);
    try {
      return await readAloud(text, {
        mode: settings?.speak_mode ?? settings?.mode ?? "system",
        session,
        language: speechTag(code),
        rate: settings?.rate ?? 1,
        onlyLanguage: true,
      });
    } catch (e) {
      setNote(e instanceof NoVoice ? t("noVoice", { language: nameOf(code) }) : failure(e));
      return false;
    }
  };

  const over = async (line: Line, view: typeof emptyRun) => {
    const text = view.text.trim();
    if (view.phase !== "succeeded" || !text) {
      setLines((all) => all.filter((l) => l.run !== line.run));
      setFailed({ ...line, why: view.phase === "cancelled" ? t("stopped") : (view.error ?? "") });
      return;
    }
    setLines((all) => all.map((l) => (l.run === line.run ? { ...l, interpreted: text } : l)));
    const heard = !aloud || (await read(text, line.pair[other(line.side)]));
    if (heard && !gone.current.signal.aborted) latest.current.goOn(other(line.side));
  };
  /** The latest of it, for what ends long after: a line that was read. */
  const latest = useRef({ over, goOn: (_: Side) => {} });
  useEffect(() => {
    latest.current = {
      over,
      goOn: (side) => {
        if (turns) listen(side);
      },
    };
  });

  const followLine = useCallback(
    (line: Line) => {
      if (!session) return;
      const { signal } = gone.current;
      let view = emptyRun;
      void follow(
        `${session.instance.url}/api/v1/runs/${line.run}/events/stream`,
        async () => ({ authorization: `Bearer ${await session.accessToken()}` }),
        (e) => {
          view = applyEvent(view, e.event, e.data);
          setComing(view.text);
        },
        { f: streaming, signal, stop: () => isTerminal(view.phase) },
      ).finally(() => {
        if (!signal.aborted) void latest.current.over(line, view);
      });
    },
    [session, streaming],
  );
  // Left: nobody is spoken to any more.
  useEffect(() => {
    const now = new AbortController();
    gone.current = now;
    return () => {
      now.abort();
      stopSpeaking();
    };
  }, []);

  const talking = voice.phase !== "idle";
  const offered = me.data?.features?.includes("interpreter");
  if (me.data && !offered)
    return (
      <View style={styles.off}>
        <Stack.Screen options={{ title: t("title") }} />
        <Notice>{t("off")}</Notice>
      </View>
    );
  const side = (which: Side) => (
    <OneSide
      side={which}
      code={pair[which]}
      lines={lines}
      coming={coming}
      waits={ask.isPending ? ask.variables : undefined}
      turned={across && which === 1}
      off={working || talking}
      able={voice.able}
      onLanguage={() => setOpen({ what: "language", side: which })}
      onListen={() => listen(which)}
      onType={() => {
        setTyped("");
        setOpen({ what: "type", side: which });
      }}
      onRead={(text, code) => void read(text, code)}
      pill={talking && listened === which ? <VoicePill voice={voice} written="" /> : null}
    />
  );
  return (
    <View style={[styles.page, { paddingBottom: insets.bottom + 8 }]}>
      <Stack.Screen
        options={{
          title: t("title"),
          headerRight: () => (
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={t("ways")}
              hitSlop={12}
              onPress={() => setOpen({ what: "ways" })}
            >
              <Icon name="settings" size={22} color={theme.accent} />
            </Pressable>
          ),
        }}
      />
      {side(1)}
      {!voice.able && <Note>{tc("dictate")}</Note>}
      {voice.kept && <VoiceKept kept={voice.kept} />}
      {(note ?? voice.note) && <Notice>{note ?? voice.note}</Notice>}
      {failed && (
        <View style={styles.failed}>
          <Notice tone="danger">{`${t("failed")}. ${failed.why}`}</Notice>
          <Button small kind="plain" label={t("retry")} disabled={working} onPress={() => say(failed)} />
        </View>
      )}
      {side(0)}
      <VoiceFirst voice={voice} />
      <Sheet
        open={open !== null}
        title={
          open?.what === "type"
            ? t("write", { language: nameOf(pair[open.side]) })
            : open?.what === "language"
              ? t(open.side === 0 ? "mine" : "theirs")
              : t("title")
        }
        close={tp("close")}
        onClose={() => setOpen(null)}
      >
        {open?.what === "language" && (
          <PickList
            options={OPTIONS}
            chosen={[pair[open.side]]}
            onPick={(code) => {
              keep({ pair: withLanguage(pair, open.side, code) });
              setOpen(null);
            }}
          />
        )}
        {open?.what === "type" && (
          <View style={styles.sheet}>
            <Field
              label={t("write", { language: ownName(pair[open.side]) })}
              value={typed}
              maxLength={MAX_CHARACTERS}
              multiline
              autoFocus
              onChangeText={setTyped}
            />
            <Button
              label={t("say")}
              disabled={!typed.trim() || working}
              onPress={() => {
                say({ side: open.side, pair, said: typed.trim() });
                setOpen(null);
              }}
            />
          </View>
        )}
        {open?.what === "ways" && (
          <View style={styles.sheet}>
            <Note>{t("about")}</Note>
            <Way
              label={t("aloud")}
              hint={t("aloudHint")}
              value={aloud}
              onChange={(on) => keep({ aloud: on })}
            />
            <Way
              label={t("turns")}
              hint={t("turnsHint")}
              value={turns}
              onChange={(on) => keep({ turns: on })}
            />
            <Way
              label={t("across")}
              hint={t("acrossHint")}
              value={across}
              onChange={(on) => keep({ across: on })}
            />
            {lines.length > 0 && (
              <Button
                kind="plain"
                label={t("again")}
                disabled={working}
                onPress={() => {
                  stopSpeaking();
                  conversation.current = null;
                  setLines([]);
                  setFailed(null);
                  setNote(null);
                  setOpen(null);
                }}
              />
            )}
            <Note>{t("private")}</Note>
          </View>
        )}
      </Sheet>
    </View>
  );
}

function Way({
  label,
  hint,
  value,
  onChange,
}: {
  label: string;
  hint: string;
  value: boolean;
  onChange: (on: boolean) => void;
}) {
  const theme = useTheme();
  return (
    <Row>
      <View style={styles.words}>
        <Text style={[styles.label, { color: theme.text }]}>{label}</Text>
        <Note>{hint}</Note>
      </View>
      <Toggle label={label} value={value} onChange={onChange} />
    </Row>
  );
}

function OneSide({
  side,
  code,
  lines,
  coming,
  waits,
  turned,
  off,
  able,
  onLanguage,
  onListen,
  onType,
  onRead,
  pill,
}: {
  side: Side;
  code: string;
  lines: Line[];
  coming: string;
  /** What was said and is not a request yet. */
  waits: Said | undefined;
  turned: boolean;
  /** Something is being said or interpreted. */
  off: boolean;
  /** This phone can listen. */
  able: boolean;
  onLanguage: () => void;
  onListen: () => void;
  onType: () => void;
  onRead: (text: string, code: string) => void;
  /** The microphone, while this side is listened to. */
  pill: React.ReactNode;
}) {
  const t = useTranslations("shared.interpreter");
  const theme = useTheme();
  const speaking = useSpeaking();
  const box = useRef<ComponentRef<typeof ScrollView>>(null);
  const language = nameOf(code);
  const shown = [
    ...lines.map((line) => ({
      key: line.run,
      own: line.side === side,
      code: line.pair[side],
      text: readBy(line, side),
    })),
    ...(waits
      ? [{ key: "waits", own: waits.side === side, code, text: waits.side === side ? waits.said : null }]
      : []),
  ];
  return (
    <View
      style={[
        styles.side,
        { backgroundColor: theme.surface, borderColor: theme.line },
        turned && styles.turned,
      ]}
    >
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`${t(side === 0 ? "mine" : "theirs")}: ${language}`}
        disabled={off}
        onPress={onLanguage}
        style={[styles.language, { borderColor: theme.line }]}
      >
        <Text style={[styles.label, { color: theme.text }]}>{ownName(code)}</Text>
        <Icon name="down" size={18} color={theme.muted} />
      </Pressable>
      <ScrollView
        ref={box}
        style={styles.lines}
        contentContainerStyle={styles.inside}
        onContentSizeChange={() => box.current?.scrollToEnd({ animated: true })}
      >
        {shown.length === 0 && !pill && <Note>{t("empty")}</Note>}
        {shown.map((l, i) => {
          const last = i === shown.length - 1;
          const words = l.text ?? (i === lines.length - 1 && !waits ? coming : "");
          return (
            <Pressable
              key={l.key}
              accessibilityRole="button"
              accessibilityHint={t(speaking ? "stopReading" : "read")}
              disabled={l.text === null}
              onPress={() => (speaking ? stopSpeaking() : onRead(words, l.code))}
              style={[
                styles.line,
                l.own && styles.own,
                {
                  backgroundColor: mix(l.own ? theme.text : theme.accent, theme.surface, l.own ? 0.07 : 0.14),
                },
              ]}
            >
              {words ? (
                <Text
                  accessibilityLiveRegion={last ? "polite" : "none"}
                  style={[last && !l.own ? styles.large : styles.said, { color: theme.text }]}
                >
                  {words}
                </Text>
              ) : (
                <ActivityIndicator accessibilityLabel={t("working")} color={theme.accent} />
              )}
            </Pressable>
          );
        })}
      </ScrollView>
      {pill ?? (
        <View style={styles.foot}>
          {able && (
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={t("speak", { language })}
              accessibilityState={{ disabled: off }}
              disabled={off}
              onPress={onListen}
              style={[styles.speak, { backgroundColor: theme.accent, opacity: off ? 0.45 : 1 }]}
            >
              <Icon name="mic" size={24} color={theme.accentText} />
              <Text style={[styles.label, { color: theme.accentText }]}>{ownName(code)}</Text>
            </Pressable>
          )}
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={t("type", { language })}
            accessibilityState={{ disabled: off }}
            disabled={off}
            onPress={onType}
            style={[styles.type, { borderColor: theme.line, opacity: off ? 0.45 : 1 }]}
          >
            <Icon name="keyboard" size={22} color={theme.muted} />
          </Pressable>
        </View>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  page: { flex: 1, gap: 10, paddingHorizontal: 12 },
  off: { padding: 16 },
  side: { flex: 1, gap: 10, borderWidth: StyleSheet.hairlineWidth, borderRadius: 20, padding: 12 },
  turned: { transform: [{ rotate: "180deg" }] },
  language: {
    minHeight: 44,
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "space-between",
    borderBottomWidth: StyleSheet.hairlineWidth,
  },
  label: { fontSize: 17, fontWeight: "600" },
  lines: { flex: 1 },
  inside: { flexGrow: 1, justifyContent: "flex-end", gap: 8 },
  line: {
    maxWidth: "92%",
    alignSelf: "flex-start",
    borderRadius: 14,
    paddingHorizontal: 12,
    paddingVertical: 8,
  },
  own: { alignSelf: "flex-end" },
  said: { fontSize: 17, lineHeight: 24 },
  large: { fontSize: 23, lineHeight: 31 },
  foot: { flexDirection: "row", alignItems: "center", justifyContent: "center", gap: 12 },
  speak: {
    minHeight: 54,
    flexDirection: "row",
    alignItems: "center",
    gap: 10,
    borderRadius: 27,
    paddingHorizontal: 24,
  },
  type: {
    width: 48,
    height: 48,
    alignItems: "center",
    justifyContent: "center",
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: 24,
  },
  failed: { gap: 8 },
  sheet: { gap: 12 },
  words: { flex: 1, gap: 2 },
});
