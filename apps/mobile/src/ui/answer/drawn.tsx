import { useMemo, useState } from "react";
import { Pressable, ScrollView, StyleSheet, View } from "react-native";
import * as Clipboard from "expo-clipboard";
import Svg, { Defs, G, Marker, Path, Rect, Text as Ink, TSpan } from "react-native-svg";
import { useTranslations } from "use-intl";
import { mix } from "@bragnan/client/chart";
import { layoutDiagram } from "@bragnan/client/diagram";
import type { ColorsView, DiagramView, GalleryView } from "@bragnan/client/views";
import { Carousel, Grid, type Shown, webPicture } from "../pictures";
import { useTheme } from "../theme";
import { useAnswer } from "./context";
import { Frame, Small, useWidth } from "./parts";
import { Text } from "@/ui/Text";

/** Boxes and arrows. */
export function Diagram(view: DiagramView) {
  const t = useTranslations("views");
  const theme = useTheme();
  const [width, measure] = useWidth();
  const drawn = useMemo(() => {
    const asked = layoutDiagram(view);
    // What goes to the right and does not fit goes down instead.
    return view.direction !== "right" || !width || asked.width <= width
      ? asked
      : layoutDiagram({ ...view, direction: "down" });
  }, [view, width]);
  const names = new Map(view.nodes.map((n) => [n.id, n.label]));
  // The same thing in words, for who cannot see it.
  const said = view.links.map(
    (l) => `${names.get(l.from) ?? l.from} → ${names.get(l.to) ?? l.to}${l.label ? ` (${l.label})` : ""}`,
  );
  return (
    <Frame title={view.title}>
      <ScrollView horizontal onLayout={measure} contentContainerStyle={styles.diagram}>
        <View accessible accessibilityRole="image" accessibilityLabel={[t("diagram"), ...said].join(". ")}>
          <Svg
            width={drawn.width + 4}
            height={drawn.height + 4}
            viewBox={`-2 -2 ${drawn.width + 4} ${drawn.height + 4}`}
          >
            <Defs>
              <Marker
                id="arrow"
                viewBox="0 0 8 8"
                refX={7}
                refY={4}
                markerWidth={7}
                markerHeight={7}
                orient="auto"
              >
                <Path d="M0 0L8 4L0 8Z" fill={theme.muted} />
              </Marker>
            </Defs>
            {drawn.arrows.map((a, i) => (
              <Path
                key={i}
                d={a.path}
                fill="none"
                stroke={theme.muted}
                strokeWidth={1.4}
                markerEnd="url(#arrow)"
              />
            ))}
            {drawn.boxes.map((b) => {
              const [cx, cy] = [b.x + b.width / 2, b.y + b.height / 2];
              const edge = b.kind === "start" || b.kind === "end";
              const look = {
                fill: edge ? mix(theme.accent, theme.surface, 0.14) : theme.bg,
                stroke: edge || b.kind === "choice" ? theme.accent : theme.muted,
                strokeWidth: 1.2,
                strokeDasharray: b.kind === "data" ? [4, 3] : undefined,
              };
              return (
                <G key={b.id}>
                  {b.kind === "choice" ? (
                    <Path
                      {...look}
                      d={`M${cx} ${b.y}L${b.x + b.width} ${cy}L${cx} ${b.y + b.height}L${b.x} ${cy}Z`}
                    />
                  ) : (
                    <Rect
                      {...look}
                      x={b.x}
                      y={b.y}
                      width={b.width}
                      height={b.height}
                      rx={edge || b.kind === "person" ? b.height / 2 : 9}
                    />
                  )}
                  <Ink x={cx} textAnchor="middle" fill={theme.text} fontSize={13}>
                    {b.lines.map((line, i) => (
                      <TSpan key={i} x={cx} y={cy + 4.5 + (i - (b.lines.length - 1) / 2) * 18}>
                        {line}
                      </TSpan>
                    ))}
                  </Ink>
                </G>
              );
            })}
            {drawn.arrows.map(
              (a, i) =>
                a.label && (
                  <G key={i}>
                    <Rect
                      x={a.x - a.label.length * 3.3 - 3}
                      y={a.y - 8}
                      width={a.label.length * 6.6 + 6}
                      height={16}
                      fill={theme.surface}
                    />
                    <Ink x={a.x} y={a.y + 4} textAnchor="middle" fill={theme.muted} fontSize={11.5}>
                      {a.label}
                    </Ink>
                  </G>
                ),
            )}
          </Svg>
        </View>
      </ScrollView>
    </Frame>
  );
}

/** Pictures of Files or of pages; one press shows a picture as large as the screen. */
export function Gallery({ title, items, layout }: GalleryView) {
  const { id } = useAnswer();
  const pictures = items.map(({ file, image, caption, link }): Shown => ({
    file,
    path: image && id ? webPicture(id, image) : undefined,
    caption,
    link,
  }));
  return (
    <Frame title={title} bare>
      {layout === "carousel" ? <Carousel pictures={pictures} /> : <Grid pictures={pictures} />}
    </Frame>
  );
}

/** A palette: a press copies a colour. */
export function Colors({ title, items }: ColorsView) {
  const t = useTranslations("views");
  const theme = useTheme();
  const [copied, setCopied] = useState<number | null>(null);
  return (
    <Frame title={title}>
      <View style={styles.gallery}>
        {items.map((item, i) => (
          <Pressable
            key={i}
            accessibilityRole="button"
            accessibilityLabel={`${t("copyColor")}: ${item.label ?? item.color}`}
            onPress={() => void Clipboard.setStringAsync(item.color).then(() => setCopied(i))}
            style={styles.color}
          >
            <View style={[styles.swatch, { backgroundColor: item.color, borderColor: theme.line }]} />
            {item.label && <Text style={[styles.strong, { color: theme.text }]}>{item.label}</Text>}
            <Small>{copied === i ? t("copied") : item.color}</Small>
          </Pressable>
        ))}
      </View>
    </Frame>
  );
}

const styles = StyleSheet.create({
  diagram: { flexGrow: 1, justifyContent: "center" },
  strong: { fontSize: 14, fontWeight: "600" },
  gallery: { flexDirection: "row", flexWrap: "wrap", gap: 10 },
  color: { flexBasis: "29%", flexGrow: 1, maxWidth: "48%", gap: 3 },
  swatch: { height: 48, borderRadius: 10, borderWidth: StyleSheet.hairlineWidth },
});
