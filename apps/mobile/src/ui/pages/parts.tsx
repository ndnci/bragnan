/** What the widgets of a page are made of. */
import type { ReactNode } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useFailure } from "../failure";
import { Icon, type IconName } from "../icons";
import { Notice } from "../kit";
import { useTheme } from "../theme";
import { Text } from "../Text";

/** Lines of a list on a page: the whole list is on its own screen. */
export const LINES = 6;

export function Line({
  icon,
  mark,
  tone,
  name,
  about,
  end,
  onPress,
}: {
  icon?: IconName;
  /** In the place of the icon. */
  mark?: ReactNode;
  tone?: string;
  name: string;
  about?: string | null;
  end?: ReactNode;
  onPress?: () => void;
}) {
  const theme = useTheme();
  const inside = (
    <>
      {icon && <Icon name={icon} color={tone ?? theme.accent} size={18} />}
      {mark}
      <View style={styles.said}>
        <Text numberOfLines={1} style={[styles.name, { color: theme.text }]}>
          {name}
        </Text>
        {about ? (
          <Text numberOfLines={1} style={[styles.about, { color: theme.muted }]}>
            {about}
          </Text>
        ) : null}
      </View>
      {end}
    </>
  );
  if (!onPress) return <View style={styles.line}>{inside}</View>;
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={[name, about].filter(Boolean).join(", ")}
      onPress={onPress}
      style={({ pressed }) => [styles.line, pressed && { opacity: 0.6 }]}
    >
      {inside}
    </Pressable>
  );
}

export function Failed({ error }: { error: unknown }) {
  const failure = useFailure();
  return <Notice tone="danger">{failure(error)}</Notice>;
}

export const styles = StyleSheet.create({
  rows: { gap: 8 },
  line: { flexDirection: "row", alignItems: "center", gap: 10, minHeight: 44, paddingVertical: 5 },
  said: { flex: 1 },
  name: { fontSize: 15, lineHeight: 21 },
  about: { fontSize: 13, lineHeight: 18 },
  strong: { fontWeight: "600" },
  when: { width: 74 },
  clock: { alignItems: "center", paddingVertical: 6 },
  symbolled: { flexDirection: "row", alignItems: "center", gap: 8 },
  time: { fontSize: 42, lineHeight: 50, fontWeight: "300", fontVariant: ["tabular-nums"] },
});
