/**
 * A button that says yes, with an arrow for the other ways to say it, as on the web: for longer, and for what. They come
 * up from the bottom of the screen, each group under what it covers.
 */
import { useState, type ComponentProps } from "react";
import { ActivityIndicator, Pressable, ScrollView, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { Icon } from "./icons";
import { Sheet } from "./Sheet";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

/** One way to say yes: for how long, and what it covers. */
export interface Answer<T extends string> {
  value: T;
  icon: ComponentProps<typeof Icon>["name"];
  name: string;
  about?: string;
  /** It cannot be chosen here: `about` says why. */
  disabled?: boolean;
}

export interface Answers<T extends string> {
  /** What this group covers, when it is more than what is asked. */
  title?: string;
  about?: string;
  answers: readonly Answer<T>[];
}

export function AnswerMenu<T extends string>({
  label,
  title,
  arrow,
  groups,
  busy,
  onPress,
  onPick,
}: {
  /** What the button says. */
  label: string;
  /** What the arrow opens, over the answers; the arrow says it to a screen reader. */
  title: string;
  arrow?: string;
  groups: readonly Answers<T>[];
  /** An answer is on its way. */
  busy: boolean;
  onPress: () => void;
  onPick: (value: T) => void;
}) {
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  const shade = { backgroundColor: theme.accent, opacity: busy ? 0.6 : 1 };
  return (
    <View style={styles.both}>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={label}
        accessibilityState={{ disabled: busy, busy }}
        disabled={busy}
        onPress={onPress}
        style={({ pressed }) => [styles.yes, shade, pressed && styles.pressed]}
      >
        {busy ? (
          <ActivityIndicator color={theme.accentText} />
        ) : (
          <Text style={[styles.label, { color: theme.accentText }]}>{label}</Text>
        )}
      </Pressable>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={arrow ?? title}
        accessibilityState={{ disabled: busy, expanded: open }}
        disabled={busy}
        onPress={() => setOpen(true)}
        style={({ pressed }) => [
          styles.arrow,
          shade,
          { borderStartColor: theme.accentText + "73" },
          pressed && styles.pressed,
        ]}
      >
        <Icon name="down" color={theme.accentText} size={18} />
      </Pressable>
      <MenuSheet open={open} title={title} groups={groups} onClose={() => setOpen(false)} onPick={onPick} />
    </View>
  );
}

/** What there is to choose, from the bottom of the screen: each with its mark, its name and what it does. */
export function MenuSheet<T extends string>({
  open,
  title,
  groups,
  onClose,
  onPick,
}: {
  open: boolean;
  title: string;
  groups: readonly Answers<T>[];
  onClose: () => void;
  onPick: (value: T) => void;
}) {
  const theme = useTheme();
  const tp = useTranslations("pick");
  return (
    <Sheet open={open} title={title} close={tp("close")} onClose={onClose}>
      <ScrollView style={styles.list}>
        {groups.map((group, i) => (
          <View key={group.title ?? i} style={i > 0 && [styles.group, { borderTopColor: theme.line }]}>
            {group.title && (
              <Text accessibilityRole="header" style={[styles.covers, { color: theme.muted }]}>
                {group.title}
              </Text>
            )}
            {group.about && <Text style={[styles.about, { color: theme.muted }]}>{group.about}</Text>}
            {group.answers.map((a) => (
              <Pressable
                key={a.value}
                accessibilityRole="button"
                accessibilityLabel={group.title ? `${a.name}. ${group.title}` : a.name}
                accessibilityHint={a.about}
                accessibilityState={{ disabled: !!a.disabled }}
                disabled={a.disabled}
                onPress={() => {
                  onClose();
                  onPick(a.value);
                }}
                style={({ pressed }) => [
                  styles.answer,
                  { opacity: a.disabled ? 0.55 : 1 },
                  pressed && { backgroundColor: theme.bg },
                ]}
              >
                <Icon name={a.icon} color={theme.accent} size={20} />
                <View style={styles.words}>
                  <Text style={[styles.name, { color: theme.text }]}>{a.name}</Text>
                  {a.about && <Text style={[styles.about, { color: theme.muted }]}>{a.about}</Text>}
                </View>
              </Pressable>
            ))}
          </View>
        ))}
      </ScrollView>
    </Sheet>
  );
}

const styles = StyleSheet.create({
  both: { flexDirection: "row" },
  yes: {
    minHeight: 40,
    minWidth: 92,
    paddingStart: 18,
    paddingEnd: 14,
    borderStartStartRadius: 20,
    borderEndStartRadius: 20,
    alignItems: "center",
    justifyContent: "center",
  },
  arrow: {
    minHeight: 40,
    minWidth: 42,
    paddingEnd: 4,
    borderStartWidth: 1,
    borderStartEndRadius: 20,
    borderEndEndRadius: 20,
    alignItems: "center",
    justifyContent: "center",
  },
  pressed: { opacity: 0.8 },
  label: { fontSize: 15, fontWeight: "600" },
  list: { flexGrow: 0 },
  group: { borderTopWidth: StyleSheet.hairlineWidth, marginTop: 6, paddingTop: 10 },
  covers: { fontSize: 13, lineHeight: 18, fontWeight: "600" },
  about: { fontSize: 13, lineHeight: 18 },
  answer: {
    minHeight: 48,
    flexDirection: "row",
    alignItems: "center",
    gap: 12,
    paddingVertical: 7,
    borderRadius: 10,
  },
  words: { flex: 1, gap: 1 },
  name: { fontSize: 16, lineHeight: 21 },
});
