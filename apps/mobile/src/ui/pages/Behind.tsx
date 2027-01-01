/** The picture behind a page (ADR-0266), the same as on the web. */
import { useState } from "react";
import { Image, StyleSheet, useWindowDimensions, View } from "react-native";
import { readyPath, VEILED, type PictureLooks } from "@bragnan/client/pagePicture";
import type { Page } from "@/pages";
import { isDemo } from "@/demo";
import { useApp } from "@/state";
import { useSource } from "../pictures";
import { useTheme } from "../theme";
import { PHOTOS } from "./photos";

/** Where the picture of a page is on the instance: another picture has another address. */
export const behindPath = (page: Pick<Page, "id" | "picture">): string | undefined =>
  page.picture?.ready
    ? readyPath(page.picture.ready)
    : page.picture && !page.picture.gone
      ? `pages/${page.id}/picture/${page.picture.id}`
      : undefined;

/** `small`: in the small picture of a page. */
export function Behind({
  path,
  looks,
  small = false,
}: {
  path: string;
  looks: PictureLooks;
  small?: boolean;
}) {
  const theme = useTheme();
  const screen = useWindowDimensions();
  const [ratio, setRatio] = useState(1.5);
  // Of a photo that comes with Bragnan the phone has a small one: enough in small, and in the demo, which has no instance.
  const photo = PHOTOS[path];
  const { session } = useApp();
  const near = photo && (small || (session && isDemo(session))) ? photo : undefined;
  const { source: far } = useSource(near ? undefined : path);
  const source = near ?? far ?? photo;
  if (!source) return null;
  const blur = looks.blurred ? (small ? 2 : 12) : 0;
  // One beside the other, two on a line, from the top of the screen to its end.
  const side = (small ? 160 : screen.width) / 2;
  const lines = Math.min(12, Math.ceil((small ? 120 : screen.height) / (side / ratio)));
  return (
    <View
      style={[StyleSheet.absoluteFill, styles.behind]}
      pointerEvents="none"
      accessibilityElementsHidden
      importantForAccessibility="no-hide-descendants"
    >
      {looks.fit === "repeat" ? (
        <View style={styles.repeated}>
          {Array.from({ length: lines * 2 }, (_, i) => (
            <Image
              key={i}
              source={source}
              blurRadius={blur}
              style={{ width: "50%", aspectRatio: ratio }}
              onLoad={
                i > 0
                  ? undefined
                  : ({ nativeEvent: { source: its } }) => {
                      if (its.width > 0 && its.height > 0) setRatio(its.width / its.height);
                    }
              }
            />
          ))}
        </View>
      ) : (
        <Image
          source={source}
          blurRadius={blur}
          resizeMode={looks.fit === "whole" ? "contain" : "cover"}
          style={[StyleSheet.absoluteFill, styles.whole]}
        />
      )}
      <View
        style={[StyleSheet.absoluteFill, { backgroundColor: theme.bg, opacity: VEILED[looks.veil] ?? 0.45 }]}
      />
    </View>
  );
}

const styles = StyleSheet.create({
  behind: { overflow: "hidden" },
  // A photo that comes with the app has its own size, which would win over the edges.
  whole: { width: "100%", height: "100%" },
  repeated: { flexDirection: "row", flexWrap: "wrap" },
});
