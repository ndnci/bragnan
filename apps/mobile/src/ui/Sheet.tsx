/** What comes up from the bottom of the screen: a title, a way out, and its content. */
import { useEffect, useRef, type ReactNode } from "react";
import { KeyboardAvoidingView, Modal, Platform, Pressable, StyleSheet, View } from "react-native";
import { SafeAreaView } from "react-native-safe-area-context";
import { Button } from "./kit";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

export function Sheet({
  open,
  title,
  close,
  closeLabel,
  onClose,
  onGone,
  children,
}: {
  open: boolean;
  title: string;
  /** What the button that closes it says. */
  close: string;
  /** The same, whole, for a screen reader. */
  closeLabel?: string;
  onClose: () => void;
  /** Once it has left the screen: an iPhone opens nothing else before. */
  onGone?: () => void;
  children: ReactNode;
}) {
  const theme = useTheme();
  const gone = useRef(onGone);
  const was = useRef(open);
  useEffect(() => {
    gone.current = onGone;
    // Only iOS says when it has gone.
    if (was.current && !open && Platform.OS !== "ios") gone.current?.();
    was.current = open;
  });
  return (
    <Modal
      visible={open}
      transparent
      statusBarTranslucent
      navigationBarTranslucent
      animationType="slide"
      onRequestClose={onClose}
      onDismiss={() => gone.current?.()}
    >
      <KeyboardAvoidingView behavior="padding" style={styles.whole}>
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
      </KeyboardAvoidingView>
    </Modal>
  );
}

const styles = StyleSheet.create({
  whole: { flex: 1 },
  shade: { flex: 1, backgroundColor: "#0006" },
  sheet: { borderTopLeftRadius: 18, borderTopRightRadius: 18, padding: 16, gap: 10, maxHeight: "75%" },
  head: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 10 },
  title: { flex: 1, fontSize: 16, lineHeight: 22, fontWeight: "700" },
});
