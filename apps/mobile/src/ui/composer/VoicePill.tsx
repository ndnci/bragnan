/**
 * The microphone while someone speaks: the waves, the time, and the two ways to end. It shows what the
 * microphone measures and nothing else: no voice, no movement.
 */
import { useEffect, useRef, useState, type ComponentRef, type RefObject } from "react";
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { clock, loudness } from "@bragnan/client/waveform";
import { useStill } from "@/presence/still";
import type { Voice } from "@/voice";
import { Icon } from "../icons";
import { useTheme } from "../theme";
import { Text } from "@/ui/Text";

const BARS = 34;
/** How often a bar joins the others. */
const EVERY_MS = 80;
/** A bar at rest, in points, and what the loudest voice adds. */
const REST = 3;
const REACH = 27;

/** Closer than this to the end, the last words are followed. */
const NEAR = 24;

/** What is being said, as it is understood: the last words stay in sight, unless the person goes back up. */
function LiveWords({ written, interim }: { written: string; interim: string }) {
  const theme = useTheme();
  const box = useRef<ComponentRef<typeof ScrollView>>(null);
  const following = useRef(true);
  return (
    <ScrollView
      ref={box}
      style={styles.live}
      nestedScrollEnabled
      keyboardShouldPersistTaps="handled"
      scrollEventThrottle={64}
      onScrollEndDrag={({ nativeEvent: e }) => {
        following.current = e.contentSize.height - e.layoutMeasurement.height - e.contentOffset.y < NEAR;
      }}
      onContentSizeChange={() => {
        if (following.current) box.current?.scrollToEnd({ animated: false });
      }}
    >
      <Text style={[styles.words, { color: theme.text }]}>
        {written} <Text style={{ color: theme.muted }}>{interim}</Text>
      </Text>
    </ScrollView>
  );
}

export function VoicePill({ voice, written }: { voice: Voice; written: string }) {
  const t = useTranslations("shared.composer.voice");
  const theme = useTheme();
  const { phase, interim } = voice;
  const listening = phase === "listening";
  const working = phase === "transcribing";
  return (
    <View accessibilityLabel={t("label")}>
      {(written.trim() || interim) && <LiveWords written={written.trim()} interim={interim} />}
      <View style={styles.pill}>
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t("cancel")}
          onPress={voice.cancel}
          style={styles.round}
        >
          <Icon name="close" color={theme.muted} size={21} />
        </Pressable>
        <View style={styles.middle}>
          {listening ? (
            <Waves level={voice.level} />
          ) : (
            <>
              <ActivityIndicator color={theme.accent} />
              <Text accessibilityLiveRegion="polite" style={[styles.said, { color: theme.muted }]}>
                {t(working ? "transcribing" : "starting")}
              </Text>
            </>
          )}
        </View>
        <Elapsed running={listening} />
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={t("finish")}
          accessibilityState={{ disabled: working }}
          disabled={working}
          onPress={voice.finish}
          style={[styles.round, { backgroundColor: theme.accent, opacity: working ? 0.45 : 1 }]}
        >
          <Icon name="check" color={theme.accentText} size={21} />
        </Pressable>
      </View>
    </View>
  );
}

/** The time spent listening; it stops, and stays, when listening does. */
function Elapsed({ running }: { running: boolean }) {
  const t = useTranslations("shared.composer.voice");
  const theme = useTheme();
  const [seconds, setSeconds] = useState(0);
  useEffect(() => {
    if (!running) return;
    const from = Date.now();
    const timer = setInterval(() => setSeconds((Date.now() - from) / 1000), 250);
    return () => clearInterval(timer);
  }, [running]);
  return (
    <Text
      accessibilityRole="timer"
      accessibilityLabel={t("elapsed")}
      style={[styles.time, { color: theme.muted }]}
    >
      {clock(seconds)}
    </Text>
  );
}

/** What was just heard, the latest at the end. With less movement, one level for all, in the colour only. */
function Waves({ level }: { level: RefObject<number> }) {
  const theme = useTheme();
  const still = useStill();
  const [heard, setHeard] = useState<readonly number[]>(() => Array.from({ length: BARS }, () => 0));
  useEffect(() => {
    const timer = setInterval(
      () => setHeard((h) => [...h.slice(1), loudness(level.current)]),
      still ? EVERY_MS * 4 : EVERY_MS,
    );
    return () => clearInterval(timer);
  }, [level, still]);
  const now = heard.at(-1) ?? 0;
  return (
    <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants" style={styles.waves}>
      {heard.map((h, i) => {
        const loud = still ? now : h;
        return (
          <View
            key={i}
            style={{
              width: 3,
              height: REST + (still ? 0 : loud * REACH),
              borderRadius: 2,
              backgroundColor: theme.accent,
              opacity: 0.35 + 0.65 * Math.min(1, loud * 2),
            }}
          />
        );
      })}
    </View>
  );
}

const styles = StyleSheet.create({
  live: { maxHeight: 170, flexGrow: 0 },
  words: { fontSize: 15, lineHeight: 21, paddingHorizontal: 9, paddingBottom: 6 },
  pill: { flexDirection: "row", alignItems: "center", gap: 8, minHeight: 52 },
  round: { width: 42, height: 42, borderRadius: 21, alignItems: "center", justifyContent: "center" },
  middle: { flex: 1, flexDirection: "row", alignItems: "center", justifyContent: "center", gap: 10 },
  said: { flexShrink: 1, fontSize: 14 },
  time: { fontSize: 14, fontVariant: ["tabular-nums"] },
  waves: {
    flex: 1,
    height: REST + REACH,
    flexDirection: "row",
    alignItems: "center",
    justifyContent: "flex-end",
    gap: 3,
    overflow: "hidden",
  },
});
