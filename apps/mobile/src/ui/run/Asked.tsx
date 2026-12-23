/** What the person asked, as a message they sent: its tail is on their side. */
import { I18nManager, StyleSheet, Text, View } from "react-native";
import Svg, { Path } from "react-native-svg";
import { useTheme } from "../theme";

export function Asked({ children }: { children: string | undefined }) {
  const theme = useTheme();
  return (
    <View style={[styles.box, { backgroundColor: theme.accent }]}>
      <Text style={[styles.text, { color: theme.accentText }]}>{children}</Text>
      <Svg
        width={20}
        height={18}
        viewBox="0 0 20 18"
        style={[styles.tail, I18nManager.isRTL && { transform: [{ scaleX: -1 }] }]}
      >
        {/* The same as .run-question on the web. */}
        <Path d="M13 0c0 8 2 13.5 7 17.5-6 1-12.5 0-16.5-2.7L0 16.5V0Z" fill={theme.accent} />
      </Svg>
    </View>
  );
}

const styles = StyleSheet.create({
  box: {
    alignSelf: "flex-end",
    maxWidth: "85%",
    marginEnd: 7,
    borderRadius: 20,
    paddingHorizontal: 14,
    paddingVertical: 9,
  },
  text: { fontSize: 16, lineHeight: 22 },
  tail: { position: "absolute", bottom: 0, end: -7 },
});
