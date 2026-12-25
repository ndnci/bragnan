/**
 * The guide of the first visit: the screen goes dark except for one real control, with a few words
 * beside it. The light and the place of the words are those of the web app (@bragnan/presence).
 */
import { useEffect, useRef, useState } from "react";
import {
  AccessibilityInfo,
  BackHandler,
  findNodeHandle,
  Pressable,
  StyleSheet,
  View,
  type HostInstance,
} from "react-native";
import Svg, { Path, Rect as Ring } from "react-native-svg";
import { useTranslations } from "use-intl";
import { cardPosition, holePath, spotlight, type Rect } from "@bragnan/presence/spotlight";
import { useLayout } from "@/layout";
import { useStill } from "@/presence/still";
import { goGuide, places, stepsHere, useGuide } from "./guideSteps";
import { Button, Note } from "./kit";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

/** The pace of the light between two places (the `t` of `e^(-dt/t)`, in milliseconds). */
const PACE = 80;
const SIDES = ["left", "top", "width", "height"] as const;

export function Guide() {
  const at = useGuide();
  return at === null ? null : <Spotlight at={at} />;
}

function Spotlight({ at }: { at: number }) {
  const t = useTranslations("guide");
  const shared = useTranslations("shared.guide");
  const theme = useTheme();
  const still = useStill();
  // The sphere projects what is done only where it is the middle of the screen; elsewhere it is in the conversation.
  const { layout, sphere } = useLayout();
  const projected = sphere && layout.flow !== "thread" && layout.id !== "focus";
  const [steps] = useState(stepsHere);
  const step = steps[at]!;
  const root = useRef<HostInstance>(null);
  const card = useRef<HostInstance>(null);
  const [screen, setScreen] = useState<{ width: number; height: number } | null>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const [light, setLight] = useState<Rect | null>(null);
  const last = at === steps.length - 1;

  // Follows the control, which can still be moving to its place.
  useEffect(() => {
    if (!screen) return;
    let frame = 0;
    let before = 0;
    let goal: Rect | null = null;
    const look = () =>
      root.current?.measureInWindow((x0, y0) =>
        places[step].current?.measureInWindow((x, y, width, height) => {
          goal = width > 0 ? spotlight({ left: x - x0, top: y - y0, width, height }, screen) : null;
        }),
      );
    look();
    const again = setInterval(look, 200);
    const tick = (now: number) => {
      frame = requestAnimationFrame(tick);
      const k = still ? 1 : before === 0 ? 0 : 1 - Math.exp(-(now - before) / PACE);
      before = now;
      const to = goal;
      if (!to) return;
      setLight((l) => {
        // The first time, it closes in on the place.
        const from = l ?? {
          left: to.left - 60,
          top: to.top - 60,
          width: to.width + 120,
          height: to.height + 120,
        };
        const mixed = { ...from };
        for (const side of SIDES) {
          const away = to[side] - from[side];
          mixed[side] = Math.abs(away) < 0.4 ? to[side] : from[side] + away * k;
        }
        return l && SIDES.every((side) => l[side] === mixed[side]) ? l : mixed;
      });
    };
    frame = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(frame);
      clearInterval(again);
    };
  }, [step, screen, still]);

  // The words are read out as they come, and the system's way back goes back in the guide.
  useEffect(() => {
    const read = setTimeout(() => {
      const node = card.current && findNodeHandle(card.current);
      if (node) AccessibilityInfo.setAccessibilityFocus(node);
    }, 200);
    const back = BackHandler.addEventListener("hardwareBackPress", () => {
      goGuide(at > 0 ? at - 1 : null);
      return true;
    });
    return () => {
      clearTimeout(read);
      back.remove();
    };
  }, [at]);

  const round = light ? (step === "sphere" ? Math.min(light.width, light.height) / 2 : 22) : 0;
  const place = screen && size.height > 0 && light ? cardPosition(light, size, screen) : null;
  return (
    <View
      ref={root}
      collapsable={false}
      accessibilityViewIsModal
      style={StyleSheet.absoluteFill}
      onLayout={(e) => {
        const { width, height } = e.nativeEvent.layout;
        setScreen({ width, height });
      }}
    >
      {/* Nothing under it answers while it speaks. */}
      <Pressable accessible={false} style={StyleSheet.absoluteFill}>
        {screen && (
          <Svg width={screen.width} height={screen.height}>
            <Path
              d={light ? holePath(light, screen, round) : `M0 0H${screen.width}V${screen.height}H0Z`}
              fill="#05060b"
              fillOpacity={0.74}
              fillRule="evenodd"
            />
            {light && (
              <Ring
                x={light.left}
                y={light.top}
                width={light.width}
                height={light.height}
                rx={Math.min(round, light.height / 2)}
                fill="none"
                stroke={theme.accent}
                strokeWidth={2}
              />
            )}
          </Svg>
        )}
      </Pressable>
      <View
        ref={card}
        collapsable={false}
        onLayout={(e) => {
          const { width, height } = e.nativeEvent.layout;
          setSize({ width, height });
        }}
        style={[
          styles.card,
          {
            backgroundColor: theme.surface,
            borderColor: theme.line,
            width: Math.min(340, (screen?.width ?? 340) - 24),
            left: place?.left ?? 0,
            top: place?.top ?? 0,
            opacity: place ? 1 : 0,
          },
        ]}
      >
        <Text accessibilityRole="header" style={[styles.title, { color: theme.text }]}>
          {step === "tabs" ? t("tabsTitle") : shared(`${step}Title`)}
        </Text>
        <Text style={[styles.body, { color: theme.muted }]}>
          {step === "inbox" ? shared("inbox") : t(step === "composer" && !projected ? "composerPlain" : step)}
        </Text>
        <View style={styles.row}>
          <Note>{shared("progress", { at: at + 1, count: steps.length })}</Note>
          <View style={styles.buttons}>
            {at > 0 ? (
              <Button kind="plain" label={shared("back")} onPress={() => goGuide(at - 1)} />
            ) : (
              <Button
                kind="plain"
                label={t("skip")}
                accessibilityLabel={shared("leave")}
                onPress={() => goGuide(null)}
              />
            )}
            <Button label={shared(last ? "done" : "next")} onPress={() => goGuide(at + 1)} />
          </View>
        </View>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  card: {
    position: "absolute",
    borderWidth: 1,
    borderRadius: 20,
    padding: 16,
    gap: 8,
    shadowColor: "#000",
    shadowOpacity: 0.3,
    shadowRadius: 24,
    shadowOffset: { width: 0, height: 10 },
    elevation: 12,
  },
  title: { fontSize: 17, lineHeight: 22, fontWeight: "700" },
  body: { fontSize: 15, lineHeight: 21 },
  row: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 8, marginTop: 6 },
  buttons: { flexDirection: "row", flexWrap: "wrap", justifyContent: "flex-end", gap: 8, flexShrink: 1 },
});
