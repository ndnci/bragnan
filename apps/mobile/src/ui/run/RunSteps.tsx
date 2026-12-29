/**
 * The steps a request goes through, side by side as on the web: what is done, what it is doing, what
 * it means to do next. Three at once on a phone, the others a swipe away; they follow the request,
 * except while somebody is looking at others. A touch opens them in full, with what was done in each.
 */
import { Fragment, useEffect, useRef, useState, type ComponentRef } from "react";
import {
  Animated,
  Easing,
  I18nManager,
  Pressable,
  ScrollView,
  StyleSheet,
  useWindowDimensions,
  View,
  type ColorValue,
} from "react-native";
import Svg, { Path } from "react-native-svg";
import { useTranslations } from "use-intl";
import type { RunStep } from "@bragnan/client";
import { currentStage, isInner, type StageState } from "@bragnan/client/stages";
import { useStill } from "@/presence/still";
import { Sources } from "../answer/links";
import { Icon, type IconName } from "../icons";
import { Note, Notice } from "../kit";
import { Sheet } from "../Sheet";
import { mix, overSky, useTheme, type Theme } from "../theme";
import { useToolName } from "../toolName";
import { useStageWords, type PhoneStage } from "./stageWords";
import { Text } from "@/ui/Text";

const CIRCLE = 54;
/** The widest a step is, however few there are. */
const WIDEST = 168;
/** How long the steps stay where the person moved them before they follow the request again. */
const HANDS_OFF = 8000;

const MARK: Partial<Record<StageState, IconName>> = {
  done: "check",
  failed: "alert",
  paused: "pause",
  stopped: "stop",
};

const colorOf = (state: StageState, theme: Theme): string =>
  ({
    todo: theme.muted,
    now: theme.accent,
    done: theme.accent,
    waiting: theme.warn,
    paused: theme.warn,
    failed: theme.danger,
    stopped: theme.muted,
  })[state];

/** How many are side by side in this width, as on the web. */
const roomIn = (width: number) => (width >= 560 ? 5 : width >= 440 ? 4 : 3);

export function RunSteps({
  runId,
  stages,
  steps,
}: {
  runId: string;
  stages: readonly PhoneStage[];
  steps: readonly RunStep[];
}) {
  const t = useTranslations("shared.run.stage");
  const theme = useTheme();
  const still = useStill();
  const row = useRef<ComponentRef<typeof ScrollView>>(null);
  const touched = useRef(0);
  // About what it gets, until it is measured: it is there with what is around it, not a moment later.
  const window = useWindowDimensions();
  const [width, setWidth] = useState(window.width - 32);
  const [open, setOpen] = useState(false);
  const at = currentStage(stages);
  const count = stages.length;
  const fit = Math.min(count, roomIn(width));
  const item = Math.min(width / fit, WIDEST);

  /** The step the request is at comes to the middle, the row stopping on a whole step. */
  const follow = (animated: boolean) => {
    if (Date.now() - touched.current < HANDS_OFF) return;
    const first = Math.min(Math.max(0, at - Math.floor(fit / 2)), count - fit);
    // Counted from the left, whichever way the language is read.
    const x = (I18nManager.isRTL ? count - fit - first : first) * item;
    row.current?.scrollTo({ x, animated });
  };
  useEffect(() => follow(!still), [at, count, item, still]);

  const hold = () => (touched.current = Date.now());
  return (
    <View style={overSky(theme)} onLayout={(e) => setWidth(e.nativeEvent.layout.width)}>
      <ScrollView
        ref={row}
        horizontal
        accessibilityRole="list"
        accessibilityLabel={t("label")}
        showsHorizontalScrollIndicator={false}
        snapToInterval={item}
        decelerationRate="fast"
        onScrollBeginDrag={hold}
        onMomentumScrollEnd={() => touched.current && hold()}
        onContentSizeChange={() => follow(false)}
        contentContainerStyle={styles.row}
      >
        {stages.map((stage, i) => (
          <Step
            key={stage.id}
            stage={stage}
            first={i === 0}
            width={item}
            still={still}
            onPress={() => setOpen(true)}
          />
        ))}
      </ScrollView>
      <Whole runId={runId} open={open} onClose={() => setOpen(false)} stages={stages} steps={steps} />
    </View>
  );
}

function Step({
  stage,
  first,
  width,
  still,
  onPress,
}: {
  stage: PhoneStage;
  first: boolean;
  width: number;
  still: boolean;
  onPress: () => void;
}) {
  const t = useTranslations("shared.run.stage.state");
  const words = useStageWords();
  const theme = useTheme();
  const { title, about } = words(stage);
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={`${about ? `${title} ${about}` : title}, ${t(stage.state)}`}
      onPress={onPress}
      style={({ pressed }) => [styles.step, { width, opacity: pressed ? 0.7 : 1 }]}
    >
      {!first && <Link state={stage.state} width={width} still={still} />}
      <Circle stage={stage} still={still} />
      <Text
        numberOfLines={2}
        style={[styles.title, { color: stage.state === "todo" ? theme.muted : theme.text }]}
      >
        {title}
      </Text>
      {about && (
        <Text numberOfLines={2} style={[styles.about, { color: theme.muted }]}>
          {about}
        </Text>
      )}
    </Pressable>
  );
}

/** The line from the step before: lit once that one is over. */
function Link({ state, width, still }: { state: StageState; width: number; still: boolean }) {
  const theme = useTheme();
  const lit = state !== "todo";
  const [grown] = useState(() => new Animated.Value(lit ? 1 : 0));
  useEffect(() => {
    if (still) return grown.setValue(lit ? 1 : 0);
    const go = Animated.timing(grown, {
      toValue: lit ? 1 : 0,
      duration: 500,
      easing: Easing.out(Easing.cubic),
      useNativeDriver: true,
    });
    go.start();
    return () => go.stop();
  }, [grown, lit, still]);
  // From one circle to the next, with a little air at each end.
  const length = Math.max(0, width - CIRCLE - 14);
  return (
    <View style={[styles.link, { width: length, start: -length / 2, backgroundColor: theme.line }]}>
      <Animated.View
        style={[
          styles.lit,
          {
            backgroundColor: colorOf(state, theme),
            transformOrigin: I18nManager.isRTL ? "right" : "left",
            transform: [{ scaleX: grown }],
          },
        ]}
      />
    </View>
  );
}

function Circle({ stage, still, size = CIRCLE }: { stage: PhoneStage; still: boolean; size?: number }) {
  const theme = useTheme();
  const { icon } = useStageWords()(stage);
  const { state } = stage;
  const color = colorOf(state, theme);
  const mark = MARK[state];
  // In the row only: a list cuts the light at its edge.
  const lit = size === CIRCLE && (state === "now" || state === "waiting");
  const breath = useLoop(state === "waiting" && !still, 900, true);
  return (
    <Animated.View
      style={[
        styles.circle,
        {
          width: size,
          height: size,
          borderRadius: size / 2,
          borderStyle: state === "todo" ? "dashed" : "solid",
          borderColor:
            state === "now" ? "transparent" : state === "waiting" ? color : mix(color, theme.line, 0.45),
          backgroundColor: state === "todo" ? theme.surface : mix(color, theme.surface, 0.1),
          boxShadow: lit ? `0 0 22px ${color}5c` : undefined,
          opacity: breath.interpolate({ inputRange: [0, 1], outputRange: [1, 0.62] }),
        },
      ]}
    >
      {state === "now" && <Turning color={color} size={size} still={still} />}
      <Icon name={icon} size={size * 0.44} color={color} />
      {mark && (
        <View style={[styles.mark, { backgroundColor: color, borderColor: theme.bg }]}>
          <Icon name={mark} size={11} color={theme.accentText} width={3} />
        </View>
      )}
    </Animated.View>
  );
}

/** The light that goes round the step it is at, brighter towards its head. */
function Turning({ color, size, still }: { color: ColorValue; size: number; still: boolean }) {
  const turn = useLoop(!still, 1400, false);
  const middle = size / 2;
  const radius = middle - 1;
  const point = (degrees: number) => {
    const a = (degrees * Math.PI) / 180;
    return `${middle + radius * Math.sin(a)} ${middle - radius * Math.cos(a)}`;
  };
  return (
    <Animated.View
      style={[
        styles.turning,
        {
          transform: [{ rotate: turn.interpolate({ inputRange: [0, 1], outputRange: ["0deg", "360deg"] }) }],
        },
      ]}
    >
      <Svg width={size} height={size}>
        {TAIL.map((opacity, i) => (
          <Path
            key={opacity}
            d={`M ${point(i * ARC)} A ${radius} ${radius} 0 0 1 ${point((i + 1) * ARC)}`}
            stroke={color}
            strokeOpacity={opacity}
            strokeWidth={2}
            fill="none"
          />
        ))}
      </Svg>
    </Animated.View>
  );
}
const TAIL = [0.08, 0.2, 0.36, 0.55, 0.78, 1];
const ARC = 42;

/** Goes from 0 to 1 for as long as it is on, again and again, or there and back. */
function useLoop(on: boolean, duration: number, back: boolean): Animated.Value {
  const [value] = useState(() => new Animated.Value(0));
  useEffect(() => {
    if (!on) return value.setValue(0);
    const go = (toValue: number) =>
      Animated.timing(value, {
        toValue,
        duration,
        easing: back ? Easing.inOut(Easing.sin) : Easing.linear,
        useNativeDriver: true,
      });
    const loop = Animated.loop(back ? Animated.sequence([go(1), go(0)]) : go(1));
    loop.start();
    return () => loop.stop();
  }, [value, on, duration, back]);
  return value;
}

/** The steps one under the other, in full, each with what was done; a plan's actions come after it. */
function Whole({
  runId,
  open,
  onClose,
  stages,
  steps,
}: {
  runId: string;
  open: boolean;
  onClose: () => void;
  stages: readonly PhoneStage[];
  steps: readonly RunStep[];
}) {
  const t = useTranslations("shared.run.stage");
  const tp = useTranslations("pick");
  const words = useStageWords();
  const theme = useTheme();
  // Without a plan, what was done is the steps themselves.
  const done = stages.some((s) => s.from.kind === "plan") ? steps.filter((s) => !isInner(s)) : [];
  return (
    <Sheet open={open} title={t("label")} close={tp("close")} onClose={onClose}>
      <ScrollView style={styles.whole} contentContainerStyle={styles.list}>
        {stages.map((stage) => {
          const { title, about } = words(stage);
          return (
            <View key={stage.id} style={styles.line}>
              <Circle stage={stage} still size={40} />
              <View style={styles.text}>
                <Text style={[styles.name, { color: theme.text }]}>{title}</Text>
                <Text style={[styles.small, { color: colorOf(stage.state, theme) }]}>
                  {t(`state.${stage.state}`)}
                </Text>
                {stage.from.kind === "actions" ? (
                  <Done steps={stage.from.steps} alone={title} />
                ) : (
                  about && <Note>{about}</Note>
                )}
              </View>
            </View>
          );
        })}
        {done.length > 0 && (
          <View style={[styles.after, { borderColor: theme.line }]}>
            <Done steps={done} />
          </View>
        )}
        {open && <Sources runId={runId} />}
      </ScrollView>
    </Sheet>
  );
}

/** What was done, with what came out of it. `alone` is a name already said above. */
function Done({ steps, alone }: { steps: readonly RunStep[]; alone?: string }) {
  const theme = useTheme();
  const toolName = useToolName();
  const t = useTranslations("shared.run.trap");
  return steps.map((s) => {
    const name = toolName(s.tool, s.title);
    const said = [name !== alone && name, s.summary].filter(Boolean).join(" · ");
    return (
      <Fragment key={s.id}>
        {said !== "" && <Text style={[styles.small, { color: theme.muted }]}>{said}</Text>}
        {s.trap && <Notice>{t(s.trap)}</Notice>}
      </Fragment>
    );
  });
}

const styles = StyleSheet.create({
  // Room for the light around the circles, which a scrolling box cuts.
  row: { flexGrow: 1, justifyContent: "center", paddingTop: 16, paddingBottom: 10 },
  step: { alignItems: "center", paddingHorizontal: 4 },
  link: { position: "absolute", top: CIRCLE / 2 - 1, height: 2, borderRadius: 2 },
  lit: { flex: 1, borderRadius: 2 },
  circle: { alignItems: "center", justifyContent: "center", borderWidth: 1 },
  // Over the border, which counts in what is inside it.
  turning: { position: "absolute", top: -1, left: -1 },
  mark: {
    position: "absolute",
    end: -4,
    bottom: -4,
    width: 20,
    height: 20,
    borderRadius: 10,
    borderWidth: 2,
    alignItems: "center",
    justifyContent: "center",
  },
  title: { marginTop: 7, fontSize: 13, lineHeight: 17, fontWeight: "500", textAlign: "center" },
  about: { marginTop: 1, fontSize: 11.5, lineHeight: 15, textAlign: "center" },
  whole: { flexGrow: 0 },
  list: { gap: 16, paddingVertical: 6, paddingHorizontal: 4 },
  line: { flexDirection: "row", gap: 14 },
  text: { flex: 1, gap: 2 },
  name: { fontSize: 16, lineHeight: 21, fontWeight: "600" },
  small: { fontSize: 13, lineHeight: 18 },
  after: { borderTopWidth: StyleSheet.hairlineWidth, paddingTop: 12, gap: 6 },
});
