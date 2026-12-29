/**
 * The check of an answer before it is given, as on the web (ADR-0237). While it works: a line that says so, and
 * unfolds what it is for and the points. Once it is over: how many hold, unfolded with a touch, and what is still not right, never folded.
 */
import { useState } from "react";
import { I18nManager, Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { broken, hasPoints, type Check, type CheckPoint } from "@bragnan/client/check";
import { Text } from "@/ui/Text";
import { Icon, type IconName } from "../icons";
import { Notice } from "../kit";
import { overSky, useTheme } from "../theme";

export function Checked({ check, done }: { check: Check | null; done: boolean }) {
  const t = useTranslations("shared.selfCheck");
  const theme = useTheme();
  if (check?.state === "unavailable") return done ? <Notice>{t("unavailable")}</Notice> : null;
  if (!hasPoints(check)) return null;
  if (done) return <Result check={check} />;
  if (check.state === "listing" || check.state === "done") return null;
  return <Progress state={check.state} points={check.points} />;
}

function Progress({ state, points }: { state: "writing" | "checking" | "correcting"; points: CheckPoint[] }) {
  const t = useTranslations("shared.selfCheck");
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  return (
    <View style={styles.whole}>
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        accessibilityLiveRegion="polite"
        onPress={() => setOpen(!open)}
        style={[styles.head, overSky(theme)]}
      >
        <Icon name="shield" color={theme.muted} size={17} />
        <Text style={[styles.said, styles.shrink, { color: theme.muted }]}>{t(`doing.${state}`)}</Text>
        <View style={{ transform: [{ rotate: open ? "0deg" : I18nManager.isRTL ? "90deg" : "-90deg" }] }}>
          <Icon name="down" color={theme.muted} size={16} />
        </View>
      </Pressable>
      {open && (
        <>
          <Text style={[styles.about, overSky(theme), { color: theme.muted }]}>{t("about")}</Text>
          <Points points={points} />
        </>
      )}
    </View>
  );
}

function Result({ check }: { check: Check }) {
  const t = useTranslations("shared.selfCheck");
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  const wrong = broken(check);
  const total = check.points.length;
  const corrected = check.corrections > 0 ? ` · ${t("corrected", { count: check.corrections })}` : "";
  return (
    <View style={styles.whole}>
      {wrong.length > 0 && (
        <Notice>
          {[
            t("broken", { count: wrong.length }),
            ...wrong.map((p) => [p.text, p.why].filter(Boolean).join(" ")),
          ].join("\n")}
        </Notice>
      )}
      <Pressable
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        onPress={() => setOpen(!open)}
        style={[styles.head, overSky(theme)]}
      >
        <Icon
          name={wrong.length > 0 ? "pointBroken" : "pointHolds"}
          color={wrong.length > 0 ? theme.warn : theme.ok}
          size={17}
        />
        <Text style={[styles.said, styles.shrink, { color: theme.muted }]}>
          {t("held", { count: total - wrong.length, total }) + corrected}
        </Text>
        <View style={{ transform: [{ rotate: open ? "0deg" : I18nManager.isRTL ? "90deg" : "-90deg" }] }}>
          <Icon name="down" color={theme.muted} size={16} />
        </View>
      </Pressable>
      {open && <Points points={check.points} />}
    </View>
  );
}

function Points({ points }: { points: CheckPoint[] }) {
  const t = useTranslations("shared.selfCheck");
  const theme = useTheme();
  return (
    <View
      accessibilityLabel={t("points")}
      style={[styles.points, { borderColor: theme.line, backgroundColor: theme.surface }]}
    >
      {points.map((p) => {
        const state = p.holds === null ? "todo" : p.holds ? "holds" : "broken";
        const [icon, color]: [IconName, string] = {
          todo: ["point", theme.muted] as [IconName, string],
          holds: ["pointHolds", theme.ok] as [IconName, string],
          broken: ["pointBroken", theme.warn] as [IconName, string],
        }[state];
        const why = [p.why, p.quote && t("quote", { quote: p.quote })].filter(Boolean).join(" ");
        return (
          <View
            key={p.text}
            accessible
            accessibilityLabel={`${p.text} ${t(`state.${state}`)}. ${why}`}
            style={styles.point}
          >
            <Icon name={icon} color={color} size={18} />
            <View style={styles.fill}>
              <Text style={[styles.words, { color: theme.text }]}>{p.text}</Text>
              {why !== "" && <Text style={[styles.why, { color: theme.muted }]}>{why}</Text>}
            </View>
          </View>
        );
      })}
    </View>
  );
}

const styles = StyleSheet.create({
  whole: { gap: 6 },
  head: {
    flexDirection: "row",
    alignItems: "center",
    gap: 6,
    minHeight: 44,
    alignSelf: "flex-start",
    paddingHorizontal: 12,
  },
  said: { fontSize: 13.5, lineHeight: 18, fontWeight: "500" },
  about: { fontSize: 13, lineHeight: 18, paddingHorizontal: 14, paddingVertical: 10, overflow: "hidden" },
  shrink: { flexShrink: 1 },
  points: {
    gap: 9,
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: 14,
    paddingHorizontal: 14,
    paddingVertical: 11,
  },
  point: { flexDirection: "row", alignItems: "flex-start", gap: 9 },
  fill: { flex: 1 },
  words: { fontSize: 14, lineHeight: 20 },
  why: { fontSize: 13, lineHeight: 18 },
});
