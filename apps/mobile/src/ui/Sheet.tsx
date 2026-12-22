/** What comes up from the bottom of the screen: a title, a way out, and its content. */
import type { ReactNode } from "react";
import { Modal, Pressable, StyleSheet, Text, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { Button } from "./kit";
import { useTheme } from "./theme";

export function Sheet({
  open,
  title,
  close,
  closeLabel,
  onClose,
  children,
}: {
  open: boolean;
  title: string;
  /** What the button that closes it says. */
  close: string;
  /** The same, whole, for a screen reader. */
  closeLabel?: string;
  onClose: () => void;
  children: ReactNode;
}) {
  const theme = useTheme();
  return (
    <Modal
      visible={open}
      transparent
      statusBarTranslucent
      navigationBarTranslucent
      animationType="slide"
      onRequestClose={onClose}
    >
      <Pressable accessible={false} style={styles.shade} onPress={onClose} />
      <SafeAreaView edges={["bottom"]} style={[styles.sheet, { backgroundColor: theme.surface }]}>
        <View style={styles.head}>
          <Text accessibilityRole="header" style={[styles.title, { color: theme.text }]}>
            {title}
          </Text>
          <Button kind="plain" label={close} accessibilityLabel={closeLabel} onPress={onClose} />
        </View>
        {children}
      </SafeAreaView>
    </Modal>
  );
}

const styles = StyleSheet.create({
  shade: { flex: 1, backgroundColor: "#0006" },
  sheet: { borderTopLeftRadius: 18, borderTopRightRadius: 18, padding: 16, gap: 10, maxHeight: "75%" },
  head: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 10 },
  title: { flex: 1, fontSize: 16, lineHeight: 22, fontWeight: "700" },
});
