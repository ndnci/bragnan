/**
 * What an arrangement of the home screen looks like: a screenshot, which the instance has for its own version, or a
 * drawing for who prefers them and when it has none.
 */
import { useState } from "react";
import { Image, Modal, Pressable, StyleSheet, useColorScheme, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useQuery } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { PHONES, type Layout } from "@bragnan/client/layouts";
import { useChoices } from "@/phone";
import { useApp } from "@/state";
import { Button } from "./kit";
import { Icon } from "./icons";
import { LayoutSketch } from "./LayoutSketch";
import { useTheme } from "./theme";

/** The proportions of the screenshots (apps/web/screenshots). */
const TALL = 844 / 390;

/** Whether the instance has screenshots: an older one, or one built without, answers with a page or with nothing. */
export function useScreenshots(): { url: string | null; asked: boolean } {
  const { instance, demo } = useApp();
  const base = demo ? undefined : instance?.url;
  const found = useQuery({
    queryKey: ["layouts", "pictures", instance?.id],
    enabled: !!base,
    staleTime: Infinity,
    retry: false,
    queryFn: async () => {
      const res = await fetch(`${base}/layouts/phone-${PHONES[0]!.id}-light.webp`, { method: "HEAD" });
      return res.ok && (res.headers.get("content-type") ?? "").startsWith("image/");
    },
  });
  return { url: base && found.data ? base : null, asked: !base || !found.isPending };
}

export function LayoutPicture({ layout, width, name }: { layout: Layout; width: number; name?: string }) {
  const theme = useTheme();
  const t = useTranslations("shared.layout");
  const own = useTranslations("settings.layout");
  const pick = useTranslations("pick");
  const insets = useSafeAreaInsets();
  const colours = useColorScheme() === "dark" ? "dark" : "light";
  const { url } = useScreenshots();
  const look = useChoices()?.layoutLook ?? "pictures";
  const [gone, setGone] = useState(false);
  const [large, setLarge] = useState(false);
  // Nobody took a picture of one that somebody made.
  if (!url || gone || look === "drawings" || layout.made)
    return <LayoutSketch layout={layout} width={width} />;
  const source = { uri: `${url}/layouts/phone-${layout.id}-${colours}.webp` };
  const picture = (
    <Image source={source} onError={() => setGone(true)} style={{ width: "100%", aspectRatio: 1 / TALL }} />
  );
  const frame = { width, borderRadius: width / 9, borderColor: theme.line };
  if (!name)
    return (
      <View
        accessibilityElementsHidden
        importantForAccessibility="no-hide-descendants"
        style={[styles.frame, frame]}
      >
        {picture}
      </View>
    );
  return (
    <>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={`${own("enlarge")}: ${name}`}
        onPress={() => setLarge(true)}
        style={[styles.frame, frame]}
      >
        {picture}
        <View style={[styles.mark, { backgroundColor: theme.surface, borderColor: theme.line }]}>
          <Icon name="full" size={13} color={theme.text} />
        </View>
      </Pressable>
      <Modal visible={large} animationType="fade" onRequestClose={() => setLarge(false)}>
        <View
          style={[
            styles.large,
            { backgroundColor: theme.bg, paddingTop: insets.top + 12, paddingBottom: insets.bottom + 12 },
          ]}
        >
          <Image
            accessibilityLabel={name}
            alt={`${t("label")}: ${name}`}
            source={source}
            resizeMode="contain"
            style={styles.whole}
          />
          <Button kind="plain" label={pick("close")} onPress={() => setLarge(false)} />
        </View>
      </Modal>
    </>
  );
}

const styles = StyleSheet.create({
  frame: { overflow: "hidden", borderWidth: 1 },
  mark: {
    position: "absolute",
    end: 5,
    bottom: 5,
    width: 24,
    height: 24,
    borderWidth: 1,
    borderRadius: 7,
    alignItems: "center",
    justifyContent: "center",
  },
  large: { flex: 1, gap: 12, paddingHorizontal: 16 },
  whole: { flex: 1, width: "100%" },
});
