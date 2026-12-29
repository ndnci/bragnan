/**
 * What a request does on the way to its answer, as it does it, as on the web (ADR-0236): what it thinks, what it
 * says and its actions. Folded under the time it worked once it is over, and opened with a touch.
 */
import { useEffect, useRef, useState, type ComponentRef } from "react";
import { I18nManager, Pressable, ScrollView, StyleSheet, View } from "react-native";
import { useFormatter, useLocale, useTranslations } from "use-intl";
import type { RunStep, RunView } from "@bragnan/client";
import { formatMinutes } from "@bragnan/client/requestLimits";
import { subjectOf } from "@bragnan/client/tools";
import {
  plain,
  shownLines,
  workedSeconds,
  writtenIn,
  type ShownLine,
  type Work,
  type WorkLine,
} from "@bragnan/client/work";
import { Text } from "@/ui/Text";
import { Icon } from "../icons";
import { overSky, useTheme } from "../theme";
import { useToolName } from "../toolName";
import { SUBJECTS } from "./stageWords";

/** Under this many points from its end, the list follows what comes. */
const NEAR = 40;

export function WorkLog({ view, done }: { view: Pick<RunView, "work" | "steps">; done: boolean }) {
  const theme = useTheme();
  const { work, steps } = view;
  /** What the person last chose; without it, open while it works. */
  const [chosen, setChosen] = useState<{ open: boolean; done: boolean } | null>(null);
  const open = chosen?.done === done ? chosen.open : !done;
  const box = useRef<ComponentRef<typeof ScrollView>>(null);
  const follows = useRef(true);
  const lines = shownLines(work, steps);
  if (lines.length === 0) return null;
  return (
    <View>
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        onPress={() => setChosen({ open: !open, done })}
        style={[styles.head, overSky(theme)]}
      >
        <Worked work={work} done={done} />
        <View style={{ transform: [{ rotate: open ? "0deg" : I18nManager.isRTL ? "90deg" : "-90deg" }] }}>
          <Icon name="down" color={theme.muted} size={16} />
        </View>
      </Pressable>
      {open && (
        <ScrollView
          ref={box}
          nestedScrollEnabled
          style={[styles.box, overSky(theme)]}
          contentContainerStyle={[styles.lines, { borderColor: theme.line }]}
          onScroll={({ nativeEvent: { contentOffset, contentSize, layoutMeasurement } }) => {
            follows.current = contentSize.height - contentOffset.y - layoutMeasurement.height < NEAR;
          }}
          scrollEventThrottle={100}
          onContentSizeChange={() => {
            if (!done && follows.current) box.current?.scrollToEnd({ animated: false });
          }}
        >
          {lines.map((shown, i) =>
            shown.step ? <Did key={shown.step.id} step={shown.step} /> : <Aloud key={i} line={shown.line} />,
          )}
        </ScrollView>
      )}
    </View>
  );
}

function Worked({ work, done }: { work: Work; done: boolean }) {
  const t = useTranslations("shared.run.work");
  const format = useFormatter();
  const theme = useTheme();
  const works = work.since !== null;
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!works) return;
    const tick = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(tick);
  }, [works]);
  const seconds = workedSeconds(work, now);
  const time = seconds < 90 ? t("seconds", { seconds }) : formatMinutes(format, Math.round(seconds / 60));
  return (
    <Text style={[styles.worked, { color: theme.muted }]}>
      {t(done || !works ? "worked" : "working", { time })}
    </Text>
  );
}

/** Words alone, since a page it read may have put a link or a picture in them. */
function Aloud({ line }: { line: Exclude<WorkLine, { kind: "step" }> }) {
  const t = useTranslations("shared.run.work");
  const theme = useTheme();
  const locale = useLocale();
  const [whole, setWhole] = useState(false);
  if (line.kind === "yours")
    return (
      <Text
        accessibilityLabel={`${t("yours")}: ${line.text}`}
        style={[styles.said, styles.yours, { backgroundColor: theme.accent, color: theme.accentText }]}
      >
        {line.text}
      </Text>
    );
  const text = plain(line.text);
  if (line.kind === "said") return <Text style={[styles.said, { color: theme.text }]}>{text}</Text>;
  // Words that most people could not read: that it thinks is enough, and they are one touch away.
  const written = writtenIn(text, locale);
  if (line.live ? written !== "theirs" : written === "other")
    return (
      <View style={{ gap: 4 }}>
        <Pressable
          accessibilityRole="button"
          accessibilityState={{ expanded: whole }}
          onPress={() => setWhole(!whole)}
          hitSlop={8}
          style={styles.apart}
        >
          <Text style={[styles.small, { color: theme.muted }]}>
            {t(line.live ? "thinking" : "thoughtApart")}
          </Text>
          <View style={{ transform: [{ rotate: whole ? "0deg" : I18nManager.isRTL ? "90deg" : "-90deg" }] }}>
            <Icon name="down" color={theme.muted} size={13} />
          </View>
        </Pressable>
        {whole && <Text style={[styles.small, { color: theme.muted }]}>{text}</Text>}
      </View>
    );
  // While it thinks, its last words are those to see.
  const words = line.live && !whole && text.length > 400 ? `…${text.slice(-400)}` : text;
  return (
    <Text
      accessibilityLabel={`${t("thought")}: ${text}`}
      accessibilityHint={whole || line.live ? undefined : t("more")}
      numberOfLines={whole || line.live ? undefined : 3}
      onPress={() => setWhole(!whole)}
      style={[styles.small, { color: theme.muted }]}
    >
      {words}
    </Text>
  );
}

function Did({ step }: { step: RunStep }) {
  const theme = useTheme();
  const toolName = useToolName();
  const states = useTranslations("shared.run.stage.state");
  const state = step.status === "failed" ? "failed" : step.status === "succeeded" ? "done" : "now";
  const name = toolName(step.tool, step.title);
  return (
    <View accessible accessibilityLabel={`${name}, ${states(state)}`} style={styles.did}>
      <Icon name={SUBJECTS[subjectOf(step)]} color={theme.accent} size={15} />
      <Text style={[styles.small, { flex: 1, color: state === "failed" ? theme.warn : theme.text }]}>
        {name}
        {step.summary ? <Text style={{ color: theme.muted }}>{` · ${step.summary}`}</Text> : null}
      </Text>
    </View>
  );
}

const styles = StyleSheet.create({
  head: {
    flexDirection: "row",
    alignItems: "center",
    alignSelf: "flex-start",
    gap: 5,
    minHeight: 44,
    paddingHorizontal: 12,
  },
  worked: { fontSize: 13.5, lineHeight: 18, fontWeight: "500", fontVariant: ["tabular-nums"] },
  box: { maxHeight: 260, flexGrow: 0, marginTop: 4 },
  lines: {
    gap: 9,
    marginStart: 12,
    marginEnd: 12,
    marginVertical: 10,
    paddingStart: 12,
    borderStartWidth: 2,
  },
  said: { fontSize: 14, lineHeight: 20 },
  yours: {
    alignSelf: "flex-end",
    maxWidth: "92%",
    paddingHorizontal: 12,
    paddingVertical: 5,
    borderRadius: 14,
    borderBottomEndRadius: 4,
    overflow: "hidden",
  },
  small: { fontSize: 13, lineHeight: 18 },
  apart: { flexDirection: "row", alignItems: "center", alignSelf: "flex-start", gap: 4 },
  did: { flexDirection: "row", alignItems: "flex-start", gap: 8 },
});
