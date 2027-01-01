/**
 * The commands of a message that begins with a slash, above what is written: the same as on the web, in the same order
 * (contracts/commands.json), each with its sign, its name and what it does.
 */
import { router } from "expo-router";
import { Pressable, ScrollView, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { commandsOf, type Named } from "@bragnan/client/commands";
import { NO_OPTIONS, sameUsual, withOption, type RequestOptions } from "@bragnan/client/requestLimits";
import { offersThinking, thinkingOff, type Thinking } from "@bragnan/client/thinking";
import { Icon, type IconName } from "../icons";
import { Note } from "../kit";
import { mix, useTheme } from "../theme";
import type { OtherWay } from "./Composer";
import {
  useFeature,
  useMay,
  useModels,
  useUrgentRule,
  useUsual,
  type Accepts,
  type Change,
  type Hurries,
  type Message,
} from "./message";
import type { Pane } from "./More";
import { Text } from "@/ui/Text";

export interface Command extends Named {
  about: string;
  icon: IconName;
  /** Why it cannot be used now. */
  off?: string | null;
  run: () => void;
}

/** What can be used now, with the texts of the web. */
export function useCommands({
  message,
  onChange,
  accepts,
  hurries,
  apart,
  working,
  together,
  onAlone,
  onPane,
  onRecent,
  onStop,
}: {
  message: Message;
  onChange: Change;
  accepts: Accepts;
  hurries: Hurries;
  /** There is a conversation to leave. */
  apart: boolean;
  working: boolean;
  /** Everybody in a shared space reads it: a goal is one person's. */
  together: boolean;
  onAlone?: (way: OtherWay) => void;
  onPane: (pane: Pane) => void;
  onRecent: () => void;
  onStop: () => void;
}): Command[] {
  const t = useTranslations("shared.commands");
  const tc = useTranslations("shared.composer");
  const ti = useTranslations("shared.interpreter");
  const tk = useTranslations("shared.thinking");
  const tp = useTranslations("private");
  const tu = useTranslations("shared.urgent");
  const tv = useTranslations("shared.selfCheck");
  const tg = useTranslations("shared.asGoal");
  const ta = useTranslations("shared.acceptAll");
  const tf = useTranslations("shared.fast");
  const mayResearch = useMay("deep_research");
  const checks = useFeature("self_check");
  const goals = useFeature("goals");
  const mayGoOn = useMay("automations");
  const interprets = useFeature("interpreter");
  const urgent = useUrgentRule();
  const { choice } = useModels(message.model);
  const usual = useUsual();
  const set = (option: Partial<RequestOptions>) => () =>
    onChange((m) => ({ ...m, options: withOption(m.options, option) }));
  const thinking = (how: Thinking): Omit<Command, "words"> | false => {
    const off = thinkingOff(choice, message.model, how);
    return (
      offersThinking(choice) && {
        title: tk(`${how}.chip`),
        about: tk(`${how}.about`),
        icon: how === "deep" ? "thinking" : "spark",
        off: off && tk(`off.${off}`),
        run: set({ thinking: how }),
      }
    );
  };
  const known: Record<string, Omit<Command, "words"> | false | undefined | null> = {
    new: onAlone &&
      apart && { title: t("new.name"), about: t("new.about"), icon: "plus", run: () => onAlone("apart") },
    topic: !message.edits && {
      title: t("topic.name"),
      about: t("topic.about"),
      icon: "history",
      run: onRecent,
    },
    private: onAlone && {
      title: tp("chip.with_memory"),
      about: tp("about.with_memory"),
      icon: "spy",
      run: () => onAlone("with_memory"),
    },
    "private blank": onAlone && {
      title: tp("chip.blank"),
      about: tp("about.blank"),
      icon: "ghost",
      run: () => onAlone("blank"),
    },
    deep: {
      title: tc("research"),
      about: tc("researchHint"),
      icon: "research",
      off: mayResearch ? null : tc("researchOff"),
      run: set({ research: true }),
    },
    fast: hurries.offered && {
      title: tf("title"),
      about: tf(hurries.now ? "now" : "hint"),
      icon: "fast",
      run: () => hurries.set(true),
    },
    "fast off": hurries.offered &&
      hurries.on && {
        title: tf("remove"),
        about: tf("offAbout"),
        icon: "hourglass",
        run: () => hurries.set(false),
      },
    goal: goals &&
      !message.edits && {
        title: tg("title"),
        about: tg("hint"),
        icon: "goal",
        off: together ? tg("space") : mayGoOn ? null : tg("role"),
        run: set({ goal: true }),
      },
    "think deep": thinking("deep"),
    "think quick": thinking("quick"),
    check: checks && { title: tv("title"), about: tv("hint"), icon: "checked", run: set({ check: true }) },
    urgent: urgent && {
      title: tu("title"),
      about: tu(`hint.${urgent}`),
      icon: "urgent",
      off: urgent === "off" ? tu("hint.off") : null,
      run: set({ urgent: true }),
    },
    accept: accepts.offered && {
      title: ta("title"),
      about: ta("hint"),
      icon: "acceptAll",
      off: accepts.shared ? ta("shared") : null,
      run: () => accepts.set(true),
    },
    "accept off": accepts.offered &&
      accepts.on && {
        title: ta("remove"),
        about: ta("offAbout"),
        icon: "shield",
        run: () => accepts.set(false),
      },
    plain: !sameUsual(usual, NO_OPTIONS) && {
      title: t("plain.name"),
      about: t("plain.about"),
      icon: "restore",
      run: () =>
        onChange((m) => ({
          ...m,
          options: { ...NO_OPTIONS, urgent: m.options.urgent, private: m.options.private },
        })),
    },
    budget: { title: tc("budget"), about: t("budget.about"), icon: "budget", run: () => onPane("budget") },
    model: {
      title: tc("model"),
      about: t("model.about"),
      icon: "model",
      off: !choice
        ? tc("modelLoading")
        : choice.allowed
          ? null
          : tc(choice.off_by === "workspace" ? "modelOffHere" : "modelOffInstance"),
      run: () => onPane("model"),
    },
    attach: { title: tc("attach"), about: t("attach.about"), icon: "attach", run: () => onPane("attach") },
    interpreter: interprets && {
      title: ti("title"),
      about: ti("hint"),
      icon: "language",
      run: () => router.push("/interpreter"),
    },
    stop: working && { title: t("stop.name"), about: t("stop.about"), icon: "stop", run: onStop },
    help: {
      title: t("help.name"),
      about: t("help.about"),
      icon: "ask",
      run: () => onChange((m) => ({ ...m, text: "/" })),
    },
  };
  return commandsOf("phone").flatMap((words) => {
    const command = known[words];
    return command ? [{ words, ...command }] : [];
  });
}

export function Commands({ commands, onPick }: { commands: Command[]; onPick: (command: Command) => void }) {
  const t = useTranslations("shared.commands");
  const theme = useTheme();
  return (
    <ScrollView
      accessibilityLabel={t("label")}
      keyboardShouldPersistTaps="handled"
      style={[styles.list, { borderColor: theme.line }]}
    >
      {commands.map((command) => (
        <Pressable
          key={command.words}
          accessibilityRole="button"
          accessibilityLabel={`${command.title}. ${command.off ?? command.about}`}
          accessibilityState={{ disabled: !!command.off }}
          disabled={!!command.off}
          onPress={() => onPick(command)}
          style={({ pressed }) => [
            styles.line,
            pressed && { backgroundColor: mix(theme.accent, theme.surface, 0.14) },
          ]}
        >
          <View style={[styles.sign, { backgroundColor: mix(theme.accent, theme.surface, 0.12) }]}>
            <Icon name={command.icon} size={20} color={command.off ? theme.muted : theme.accent} />
          </View>
          <View style={styles.words}>
            <Text style={[styles.name, { color: command.off ? theme.muted : theme.text }]}>
              {command.title}
            </Text>
            <Note>{command.off ?? command.about}</Note>
          </View>
        </Pressable>
      ))}
    </ScrollView>
  );
}

const styles = StyleSheet.create({
  list: { maxHeight: 264, borderBottomWidth: 1, marginBottom: 6 },
  line: { flexDirection: "row", alignItems: "center", gap: 12, padding: 8, borderRadius: 12 },
  sign: { width: 36, height: 36, borderRadius: 10, alignItems: "center", justifyContent: "center" },
  words: { flex: 1 },
  name: { fontSize: 15, fontWeight: "500" },
});
