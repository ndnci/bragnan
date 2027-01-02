/** The few building blocks every screen uses, with accessible names and large touch targets. */
import { useRef, useState, type ComponentProps, type ComponentRef, type ReactNode, type Ref } from "react";
import {
  ActivityIndicator,
  KeyboardAvoidingView,
  Platform,
  Pressable,
  ScrollView,
  StyleSheet,
  Switch,
  View,
  type AccessibilityState,
  type HostInstance,
  type TextInputProps,
  type ViewStyle,
} from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { Icon } from "./icons";
import { mix, overSky, useTheme } from "./theme";
import { Text, TextInput } from "@/ui/Text";

export function Screen({
  children,
  scroll = true,
  scroller,
}: {
  children: ReactNode;
  scroll?: boolean;
  /** For a screen that brings one of its parts into view. */
  scroller?: Ref<ComponentRef<typeof ScrollView>>;
}) {
  const t = useTheme();
  // What does not scroll has the height of the screen to share.
  const body = <View style={[styles.body, !scroll && styles.fill]}>{children}</View>;
  return (
    <SafeAreaView style={[styles.fill, { backgroundColor: t.bg }]} edges={["left", "right", "bottom"]}>
      {!scroll ? (
        body
      ) : Platform.OS === "ios" ? (
        <ScrollView ref={scroller} keyboardShouldPersistTaps="handled" automaticallyAdjustKeyboardInsets>
          {body}
        </ScrollView>
      ) : (
        <AboveKeyboard>
          <ScrollView ref={scroller} keyboardShouldPersistTaps="handled">
            {body}
          </ScrollView>
        </AboveKeyboard>
      )}
    </SafeAreaView>
  );
}

/**
 * Keeps what it holds above the keyboard: how far down the screen it starts is measured, since what is
 * above it (a header, a notice) is not in what the system says of the keyboard. The safe area at the
 * bottom does not count the keyboard, on Android either. Where the system makes the window smaller by
 * itself, nothing is under the keyboard any more and nothing is added.
 */
export function AboveKeyboard({ children }: { children: ReactNode }) {
  const box = useRef<HostInstance>(null);
  const [top, setTop] = useState(0);
  return (
    <View
      ref={box}
      style={styles.fill}
      onLayout={() => box.current?.measure((_x, _y, _w, _h, _left, top) => setTop(top))}
    >
      <KeyboardAvoidingView style={styles.fill} behavior="padding" keyboardVerticalOffset={top}>
        {children}
      </KeyboardAvoidingView>
    </View>
  );
}

export function Title({ children }: { children: ReactNode }) {
  const t = useTheme();
  return (
    <Text accessibilityRole="header" style={[styles.title, { color: t.text }]}>
      {children}
    </Text>
  );
}

export function Label({ children, muted }: { children: ReactNode; muted?: boolean }) {
  const t = useTheme();
  return <Text style={[styles.label, { color: muted ? t.muted : t.text }]}>{children}</Text>;
}

/** A few words beside something, or that it went well (`ok`); what went wrong or needs care is a `Notice`. */
export function Note({
  children,
  tone,
  strong,
  over,
}: {
  children: ReactNode;
  tone?: "ok";
  strong?: boolean;
  /** It stands on the sky of the conversation. */
  over?: boolean;
}) {
  const t = useTheme();
  const color = tone ? t[tone] : strong ? t.text : t.muted;
  return (
    <Text
      accessibilityLiveRegion={tone ? "polite" : "none"}
      style={[styles.note, { color }, strong && { fontWeight: "600" }, over && [styles.over, overSky(t)]]}
    >
      {children}
    </Text>
  );
}

/**
 * What went wrong or needs care, on a background of its own with its mark, as the Alert of the web app: never only
 * words in a colour.
 */
export function Notice({
  children,
  tone = "warn",
}: {
  children: ReactNode;
  tone?: "danger" | "warn" | "ok";
}) {
  const t = useTheme();
  return (
    <View
      accessibilityRole="alert"
      accessibilityLiveRegion="polite"
      style={[
        styles.alert,
        { backgroundColor: mix(t[tone], t.surface, 0.12), borderColor: mix(t[tone], t.surface, 0.3) },
      ]}
    >
      <Icon name={tone === "ok" ? "check" : "alert"} color={t[tone]} size={18} />
      <Text style={[styles.note, { flex: 1, color: t.text }]}>{children}</Text>
    </View>
  );
}

/** The state of something, in a word or two, as a small coloured pill. */
export function Badge({
  children,
  icon,
  tone,
}: {
  children: ReactNode;
  icon?: ComponentProps<typeof Icon>["name"];
  /** `muted` for a state that asks for nothing. */
  tone: "danger" | "warn" | "ok" | "accent" | "muted";
}) {
  const t = useTheme();
  return (
    <View style={[styles.badge, { backgroundColor: mix(t[tone], t.surface, 0.14) }]}>
      {icon && <Icon name={icon} color={t[tone]} size={12} />}
      <Text style={[styles.badgeText, { color: t[tone] }]}>{children}</Text>
    </View>
  );
}

export function Card({ children, style }: { children: ReactNode; style?: ViewStyle }) {
  const t = useTheme();
  return (
    <View style={[styles.card, { backgroundColor: t.surface, borderColor: t.line }, style]}>{children}</View>
  );
}

/** The buttons of a card, on a line that wraps; `end`: the answers of a question, where a thumb is. */
export function Actions({
  children,
  end,
  start,
}: {
  children: ReactNode;
  end?: boolean;
  /** Another way than the buttons, at the other side of the line. */
  start?: ReactNode;
}) {
  return (
    <View style={[styles.actions, end && { justifyContent: "flex-end" }]}>
      {start && <View style={styles.start}>{start}</View>}
      {/* Together on one line, even when that has to be the next one. */}
      {start ? <View style={[styles.actions, styles.together]}>{children}</View> : children}
    </View>
  );
}

/** A few words to press, beside buttons. */
export function LinkText({
  label,
  onPress,
  disabled,
}: {
  label: string;
  onPress: () => void;
  disabled?: boolean;
}) {
  const t = useTheme();
  return (
    <Pressable accessibilityRole="button" disabled={disabled} hitSlop={12} onPress={onPress}>
      <Text style={[styles.link, { color: t.accent }]}>{label}</Text>
    </Pressable>
  );
}

/** What a card is about, after its mark; `end`: its state. */
export function Heading({
  icon,
  tone = "accent",
  children,
  end,
}: {
  icon: ComponentProps<typeof Icon>["name"];
  tone?: "accent" | "warn" | "ok" | "muted";
  children: ReactNode;
  end?: ReactNode;
}) {
  const t = useTheme();
  return (
    <View style={styles.heading}>
      <Icon name={icon} color={t[tone]} size={20} />
      <View style={styles.fill}>
        <Label>{children}</Label>
      </View>
      {end}
    </View>
  );
}

/**
 * As on the web: `primary` once in a card, `light` for something else worth doing, `neutral` for a no or what can wait,
 * `danger` for what is lost, `quiet` without a box.
 */
export function Button({
  label,
  onPress,
  kind = "primary",
  icon,
  small,
  busy,
  disabled,
  expanded,
  accessibilityLabel,
  accessibilityHint,
}: {
  label: string;
  onPress: () => void;
  kind?: "primary" | "light" | "plain" | "neutral" | "danger" | "quiet";
  icon?: ComponentProps<typeof Icon>["name"];
  /** Beside others that go with what is written. */
  small?: boolean;
  busy?: boolean;
  disabled?: boolean;
  /** Whether what it shows or puts away is in sight. */
  expanded?: boolean;
  accessibilityLabel?: string;
  /** What it does, read after its name. */
  accessibilityHint?: string;
}) {
  const t = useTheme();
  const off = disabled || busy;
  // Never see-through: on the home screen, planets go by behind it.
  const bg =
    kind === "primary"
      ? t.accent
      : kind === "light"
        ? mix(t.accent, t.surface, 0.14)
        : kind === "quiet"
          ? "transparent"
          : t.surface;
  const fg = {
    primary: t.accentText,
    light: t.accent,
    plain: t.accent,
    neutral: t.text,
    danger: t.danger,
    quiet: t.muted,
  }[kind];
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={accessibilityLabel ?? label}
      accessibilityHint={accessibilityHint}
      accessibilityState={{ disabled: !!off, busy: !!busy, expanded }}
      disabled={off}
      onPress={onPress}
      hitSlop={small ? 5 : undefined}
      style={({ pressed }) => [
        styles.button,
        small && styles.small,
        {
          backgroundColor: bg,
          borderColor: kind === "primary" || kind === "light" || kind === "quiet" ? bg : t.line,
          opacity: off ? 0.5 : pressed ? 0.8 : 1,
        },
      ]}
    >
      {busy ? (
        <ActivityIndicator color={fg} />
      ) : (
        <View style={styles.named}>
          {icon && <Icon name={icon} color={fg} size={small ? 15 : 18} />}
          <Text style={[styles.buttonText, small && styles.smallText, { color: fg }]}>{label}</Text>
        </View>
      )}
    </Pressable>
  );
}

/** A mark to press, where its name would take the room of what it is about; a screen reader says it. */
export function IconButton({
  icon,
  label,
  onPress,
  tone = "muted",
  busy,
  disabled,
  chosen,
}: {
  icon: ComponentProps<typeof Icon>["name"];
  label: string;
  onPress: () => void;
  tone?: "muted" | "accent" | "danger" | "warn";
  busy?: boolean;
  disabled?: boolean;
  /** For one that stays pressed. */
  chosen?: boolean;
}) {
  const t = useTheme();
  const off = disabled || busy;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={{ disabled: !!off, busy: !!busy, selected: chosen }}
      disabled={off}
      hitSlop={4}
      onPress={onPress}
      style={({ pressed }) => [styles.icon, { opacity: off ? 0.5 : pressed ? 0.6 : 1 }]}
    >
      {busy ? (
        <ActivityIndicator size="small" color={t[tone]} />
      ) : (
        <Icon name={icon} color={t[tone]} size={20} />
      )}
    </Pressable>
  );
}

export function Field({ label, ...props }: TextInputProps & { label: string }) {
  const t = useTheme();
  return (
    <View style={styles.field}>
      <Text style={[styles.note, { color: t.muted }]}>{label}</Text>
      <TextInput
        accessibilityLabel={label}
        placeholderTextColor={t.muted}
        textAlignVertical={props.multiline ? "top" : undefined}
        style={[
          styles.input,
          props.multiline && styles.lines,
          { color: t.text, borderColor: t.line, backgroundColor: t.surface },
        ]}
        {...props}
      />
    </View>
  );
}

export function Row({
  children,
  onPress,
  accessibilityLabel,
  accessibilityRole = "button",
  accessibilityState,
}: {
  children: ReactNode;
  onPress?: () => void;
  accessibilityLabel?: string;
  /** A row that is ticked, rather than one that opens something. */
  accessibilityRole?: "button" | "checkbox";
  accessibilityState?: AccessibilityState;
}) {
  const t = useTheme();
  const style = [styles.row, { borderColor: t.line }];
  if (!onPress) return <View style={style}>{children}</View>;
  return (
    <Pressable
      accessibilityRole={accessibilityRole}
      accessibilityState={accessibilityState}
      accessibilityLabel={accessibilityLabel}
      onPress={onPress}
      style={style}
    >
      {children}
    </Pressable>
  );
}

/** On or off. The system's own colours barely show on a dark background once it is off. */
export function Toggle({
  label,
  value,
  disabled,
  onChange,
}: {
  label: string;
  value: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
}) {
  const t = useTheme();
  return (
    <Switch
      accessibilityLabel={label}
      value={value}
      disabled={disabled}
      onValueChange={onChange}
      trackColor={{ false: t.muted, true: t.accent }}
      ios_backgroundColor={t.muted}
      // White on both themes: the surface of the dark one is the colour of the card under it.
      thumbColor="#ffffff"
    />
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1 },
  body: { padding: 16, gap: 12 },
  title: { fontSize: 22, fontWeight: "600" },
  label: { fontSize: 16 },
  badge: {
    flexDirection: "row",
    alignItems: "center",
    alignSelf: "flex-start",
    gap: 4,
    maxWidth: "100%",
    paddingHorizontal: 8,
    paddingVertical: 2,
    borderRadius: 999,
  },
  badgeText: { flexShrink: 1, fontSize: 12, lineHeight: 16, fontWeight: "600" },
  alert: {
    flexDirection: "row",
    alignItems: "flex-start",
    gap: 10,
    borderWidth: 1,
    borderRadius: 12,
    padding: 12,
  },
  over: { alignSelf: "flex-start", paddingHorizontal: 12, paddingVertical: 6, overflow: "hidden" },
  note: { fontSize: 13, lineHeight: 18 },
  card: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 14, padding: 14, gap: 10 },
  button: {
    minHeight: 44,
    borderRadius: 12,
    borderWidth: 1,
    paddingHorizontal: 16,
    alignItems: "center",
    justifyContent: "center",
  },
  buttonText: { flexShrink: 1, fontSize: 16, fontWeight: "600", textAlign: "center" },
  named: { flexDirection: "row", alignItems: "center", gap: 6 },
  start: {
    flexGrow: 1,
    flexDirection: "row",
    flexWrap: "wrap",
    columnGap: 14,
    rowGap: 8,
    paddingVertical: 6,
  },
  link: { fontSize: 13, lineHeight: 18, fontWeight: "500" },
  heading: { flexDirection: "row", alignItems: "flex-start", gap: 8 },
  together: { flexGrow: 1, justifyContent: "flex-end" },
  actions: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 8 },
  icon: { width: 38, height: 38, alignItems: "center", justifyContent: "center" },
  small: { minHeight: 34, borderRadius: 17, paddingHorizontal: 13 },
  smallText: { fontSize: 13 },
  field: { gap: 4 },
  input: { minHeight: 44, borderWidth: 1, borderRadius: 12, paddingHorizontal: 12, fontSize: 16 },
  /** One sees that there is room for several lines before writing the second one. */
  lines: { minHeight: 96 },
  row: {
    minHeight: 48,
    flexDirection: "row",
    alignItems: "center",
    gap: 10,
    paddingVertical: 10,
    borderBottomWidth: StyleSheet.hairlineWidth,
  },
});
