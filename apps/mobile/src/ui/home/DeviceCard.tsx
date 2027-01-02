/** The devices of a home, each in its card (ADR-0306): the same as on the web. Nothing is commanded without a press. */
import { Alert, Pressable, StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import {
  degreesSaid,
  isActive,
  letsIn,
  pressOf,
  saidOf,
  warmer,
  type HomeAction,
  type HomeDevice,
  type HomeDeviceKind,
  type HomeSpeech,
} from "@bragnan/client/home";
import type { useCommand } from "@/home";
import { useFailure } from "../failure";
import { Icon, type IconName } from "../icons";
import { useApiProblem } from "../pages/ApiFields";
import { Slide } from "../Slide";
import { mix, useTheme } from "../theme";
import { Text } from "../Text";

const ICONS: Record<HomeDeviceKind, IconName> = {
  light: "bulb",
  switch: "socket",
  fan: "fan",
  humidifier: "droplet",
  cover: "window",
  valve: "droplet",
  lock: "lock",
  climate: "temperature",
  media_player: "speaker",
  scene: "sparkles",
  script: "play",
  button: "press",
  sensor: "gauge",
  binary_sensor: "router",
  person: "person",
};
/** What it measures or opens says more than its kind. */
const BY_CLASS: Record<string, IconName> = {
  garage: "garage",
  garage_door: "garage",
  door: "door",
  gate: "door",
  tv: "television",
  temperature: "temperature",
  humidity: "droplet",
  moisture: "ripple",
  water: "droplet",
  power: "bolt",
  energy: "bolt",
  battery: "battery",
  illuminance: "sun",
  smoke: "flame",
  gas: "flame",
  motion: "walk",
  occupancy: "person",
  presence: "person",
};
/** In the order of the list they are chosen in. */
export const KINDS = Object.keys(ICONS) as HomeDeviceKind[];

export const iconOf = (device: HomeDevice): IconName =>
  device.kind === "lock" && isActive(device)
    ? "lockOpen"
    : (BY_CLASS[device.class ?? ""] ?? ICONS[device.kind]);

/** What it says now, and degrees, in the language of the app. */
export function useSaid() {
  const t = useTranslations("shared.pages.devices");
  const format = useFormatter();
  const speech: HomeSpeech = {
    state: (word) => t(`states.${word}`),
    now: (degrees) => t("now", { degrees }),
    code: () => t("code"),
    number: (n, options) => format.number(n, options),
    date: (at) => format.dateTime(at, { dateStyle: "medium", timeStyle: "short" }),
  };
  return {
    say: (device: HomeDevice) => saidOf(device, speech),
    degrees: (n: number, unit?: string | null) => degreesSaid(n, unit, speech),
  };
}

/** Asks a device for something: what lets somebody in is asked first, and what was not done is said. `named`: its system. */
export function useSend(command: ReturnType<typeof useCommand>, named?: string) {
  const t = useTranslations("shared.pages.devices");
  const ts = useTranslations("shared.pages.sure");
  const tp = useTranslations("shared.pages");
  const failure = useFailure();
  const problemOf = useApiProblem();
  return (device: HomeDevice, action: HomeAction, value?: number) => {
    const act = () =>
      command.mutate(
        { device: device.id, action, value },
        {
          onError: (e: Error) => Alert.alert(failure(e)),
          onSuccess: ({ problem: why, said }) => {
            if (why) Alert.alert(t("notDone", { name: device.name }), said ?? problemOf(why, named));
          },
        },
      );
    const asks = letsIn(device, action);
    if (!asks) return act();
    const which = asks === "unlock" ? "deviceUnlock" : "deviceOpen";
    Alert.alert(ts(`${which}.title`, { name: device.name }), ts(`${which}.what`), [
      { text: tp("cancel"), style: "cancel" },
      { text: ts(`${which}.do`), onPress: act },
    ]);
  };
}

/** A device: what it says now, and its buttons. */
export function DeviceCard({
  device,
  tone,
  off,
  raised = false,
  onSend,
}: {
  device: HomeDevice;
  tone: string;
  /** On the screen itself and not in a widget: a card that is off would have the color of what is behind it. */
  raised?: boolean;
  /** Nothing can be commanded. */
  off: boolean;
  onSend: (action: HomeAction, value?: number) => void;
}) {
  const t = useTranslations("shared.pages.devices");
  const theme = useTheme();
  const { say, degrees } = useSaid();
  const active = isActive(device);
  const press = pressOf(device);
  const has = (action: HomeAction) => device.can.includes(action);
  const does = (action: HomeAction) => t(`does.${action}`, { name: device.name });
  const said = say(device);
  const figure = device.kind === "sensor";
  const head = (
    <View style={styles.head}>
      <View
        style={[
          styles.mark,
          // Always one, that of its card when there is nothing to show: Android draws a square for one that comes later.
          { backgroundColor: active ? tone : mix(tone, theme.surface, press ? 0.2 : 0.06) },
        ]}
      >
        <Icon name={iconOf(device)} size={18} color={active ? theme.surface : press ? tone : theme.muted} />
      </View>
      <View style={styles.words}>
        <Text numberOfLines={2} style={[styles.name, { color: theme.text }]}>
          {device.name}
        </Text>
        {said !== "" && (
          <Text
            numberOfLines={figure ? 1 : 2}
            style={[figure ? styles.figure : styles.said, { color: figure ? theme.text : theme.muted }]}
          >
            {said}
          </Text>
        )}
      </View>
    </View>
  );
  const round = (icon: IconName, label: string, onPress: () => void, disabled = false) => (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ disabled: off || disabled }}
      disabled={off || disabled}
      hitSlop={3}
      onPress={onPress}
      style={({ pressed }) => [
        styles.round,
        { backgroundColor: mix(tone, theme.surface, pressed ? 0.4 : 0.24) },
        (off || disabled) && styles.off,
      ]}
    >
      <Icon name={icon} size={18} color={tone} width={2} />
    </Pressable>
  );
  const degree = (by: 1 | -1) => {
    const next = warmer(device, by);
    return round(
      by === 1 ? "plus" : "minus",
      t(by === 1 ? "warmer" : "colder", { name: device.name }),
      () => next !== null && onSend("temperature", next),
      next === null,
    );
  };
  return (
    <View
      style={[
        styles.card,
        {
          backgroundColor: raised && !active ? theme.surface : mix(tone, theme.surface, active ? 0.15 : 0.06),
        },
        raised && { borderWidth: 1, borderColor: active ? "transparent" : theme.line },
        device.state === "unavailable" && styles.away,
      ]}
    >
      {press ? (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={does(press)}
          accessibilityHint={said || undefined}
          accessibilityState={{ disabled: off }}
          disabled={off}
          onPress={() => onSend(press)}
          style={({ pressed }) => pressed && styles.pressed}
        >
          {head}
        </Pressable>
      ) : (
        head
      )}
      {(has("open") || has("close")) && (
        <View style={styles.buttons}>
          {has("open") && round("toTop", does("open"), () => onSend("open"))}
          {has("stop") && round("stopped", does("stop"), () => onSend("stop"))}
          {has("close") && round("toBottom", does("close"), () => onSend("close"))}
        </View>
      )}
      {has("temperature") && (
        <View style={[styles.buttons, styles.between]}>
          {degree(-1)}
          <Text style={[styles.figure, { color: theme.text }]}>
            {degrees(device.target ?? 0, device.unit)}
          </Text>
          {degree(1)}
        </View>
      )}
      {device.kind === "climate" && (has("on") || has("off")) && (
        <Pressable
          accessibilityRole="button"
          accessibilityLabel={does(active ? "off" : "on")}
          accessibilityState={{ disabled: off || !has(active ? "off" : "on") }}
          disabled={off || !has(active ? "off" : "on")}
          hitSlop={8}
          onPress={() => onSend(active ? "off" : "on")}
          style={({ pressed }) => [styles.turn, pressed && styles.pressed, off && styles.off]}
        >
          <Text style={[styles.turnText, { color: tone }]}>{t(active ? "turnOff" : "turnOn")}</Text>
        </Pressable>
      )}
      {has("level") && !off && (active || device.kind === "cover" || device.kind === "valve") && (
        <Slide
          bare
          tone={tone}
          label={t("level", { name: device.name })}
          value={device.level ?? 0}
          min={device.kind === "light" ? 1 : 0}
          max={100}
          step={1}
          onDone={(n) => onSend("level", n)}
        />
      )}
    </View>
  );
}

/** Two cards on a line. */
export const CARDS = {
  flexDirection: "row",
  flexWrap: "wrap",
  justifyContent: "space-between",
  rowGap: 8,
} as const;

const styles = StyleSheet.create({
  card: { width: "48.7%", borderRadius: 14, padding: 10, gap: 8 },
  away: { opacity: 0.6 },
  head: { flexDirection: "row", alignItems: "center", gap: 9 },
  mark: { width: 32, height: 32, borderRadius: 16, alignItems: "center", justifyContent: "center" },
  words: { flex: 1 },
  name: { fontSize: 14, lineHeight: 19, fontWeight: "500" },
  said: { fontSize: 12, lineHeight: 17 },
  figure: { fontSize: 16, lineHeight: 22, fontWeight: "600", fontVariant: ["tabular-nums"] },
  buttons: { flexDirection: "row", alignItems: "center", justifyContent: "center", gap: 7 },
  between: { justifyContent: "space-between" },
  round: { width: 36, height: 36, borderRadius: 10, alignItems: "center", justifyContent: "center" },
  turn: { alignSelf: "center", paddingHorizontal: 10, paddingVertical: 4 },
  turnText: { fontSize: 13, lineHeight: 18, fontWeight: "600" },
  off: { opacity: 0.5 },
  pressed: { opacity: 0.6 },
});
