import { createContext, useContext, useState, type ReactNode } from "react";
import { StyleSheet, View, type LayoutChangeEvent, type StyleProp, type TextStyle } from "react-native";
import { parseInline } from "@bragnan/client";
import type { Tone } from "@bragnan/client/views";
import { Markdown, Words } from "../Markdown";
import { useTheme, type Theme } from "../theme";
import { Text } from "@/ui/Text";

export { Act } from "./Act";

/** One line of text: its marks, and its formulas with the values of now. */
export function Line({ children, style }: { children: string; style?: StyleProp<TextStyle> }) {
  const theme = useTheme();
  return (
    <Text style={[styles.line, { color: theme.text }, style]}>
      <Words content={parseInline(children, { app: true })} />
    </Text>
  );
}

/** Several lines: Markdown, where other views may be. */
export const Prose = ({ children, muted }: { children: string; muted?: boolean }) => (
  <Markdown source={children} muted={muted} />
);

/** A small text beside something more important. */
export function Small({ children, style }: { children: ReactNode; style?: StyleProp<TextStyle> }) {
  const theme = useTheme();
  return <Text style={[styles.small, { color: theme.muted }, style]}>{children}</Text>;
}

/** What acts on the whole view around, whichever it is: how a live one is kept up to date. */
export const FrameActions = createContext<ReactNode>(null);
/** The view is alone in a card that has a border already: a widget of a page. */
export const InCard = createContext(false);

/** The place of a view in the answer, under its title, with what acts on it at the end of the line. */
export function Frame({
  title,
  actions,
  bare = false,
  children,
}: {
  title?: string;
  actions?: ReactNode;
  /** Without a border: what is inside has its own. */
  bare?: boolean;
  children: ReactNode;
}) {
  const theme = useTheme();
  const around = useContext(FrameActions);
  const inCard = useContext(InCard);
  return (
    <View style={[styles.frame, !bare && !inCard && [styles.framed, { borderColor: theme.line }]]}>
      {(title || actions || around) && (
        <View style={styles.head}>
          <View style={styles.grow} accessibilityRole="header">
            {title && <Line style={styles.title}>{title}</Line>}
          </View>
          {actions}
          {around && <View style={styles.around}>{around}</View>}
        </View>
      )}
      {/* A view inside this one has its own. */}
      <FrameActions.Provider value={null}>{children}</FrameActions.Provider>
    </View>
  );
}

/** The ink of a tone; a word or a sign says the same thing beside it. */
export const toneInk = (theme: Theme, tone: Tone = "info"): string =>
  ({
    info: theme.accent,
    good: theme.ok,
    warning: theme.warn,
    danger: theme.danger,
    neutral: theme.muted,
  })[tone];

/** A word in its tone: "Best value", "Friday". */
export function Tag({ tone, children }: { tone?: Tone; children: string }) {
  const theme = useTheme();
  const ink = toneInk(theme, tone);
  return (
    <View style={[styles.tag, { borderColor: ink }]}>
      <Text style={[styles.tagText, { color: ink }]}>{children}</Text>
    </View>
  );
}

/** The width a drawing has, known once it is on the screen. */
export function useWidth(): [number, (e: LayoutChangeEvent) => void] {
  const [width, setWidth] = useState(0);
  return [width, (e) => setWidth(Math.round(e.nativeEvent.layout.width))];
}

const styles = StyleSheet.create({
  line: { fontSize: 15, lineHeight: 21 },
  small: { fontSize: 13, lineHeight: 18 },
  frame: { gap: 10 },
  framed: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 12, padding: 12 },
  head: { flexDirection: "row", alignItems: "center", gap: 10 },
  grow: { flex: 1 },
  around: { flexDirection: "row", alignItems: "center" },
  title: { fontWeight: "600" },
  tag: {
    alignSelf: "flex-start",
    borderWidth: 1,
    borderRadius: 999,
    paddingHorizontal: 8,
    paddingVertical: 1,
  },
  tagText: { fontSize: 12, fontWeight: "600" },
});
