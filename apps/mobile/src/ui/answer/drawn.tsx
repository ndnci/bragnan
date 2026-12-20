import { memo, useMemo, useState } from "react";
import { Linking, Modal, Pressable, ScrollView, StyleSheet, Text, View } from "react-native";
import * as Clipboard from "expo-clipboard";
import Svg, { Circle, Defs, G, Marker, Path, Rect, Text as Ink, TSpan } from "react-native-svg";
import { useLocale, useTranslations } from "use-intl";
import { mix } from "@bragnan/client/chart";
import { layoutDiagram } from "@bragnan/client/diagram";
import { framed, mapLink, project, shades, WORLD, type World } from "@bragnan/client/map";
import type { ColorsView, DiagramView, GalleryView, MapView } from "@bragnan/client/views";
import shapes from "@bragnan/client/world.json";
import { FilePicture } from "../FilePicture";
import { useTheme } from "../theme";
import { useWrite } from "./context";
import { Act, Frame, Line, Small, useWidth } from "./parts";

const world = shapes as unknown as World;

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

/** The countries a map has no word on: drawn once, whatever is over them. */
const Land = memo(function Land({ fill, stroke, line }: { fill: string; stroke: string; line: number }) {
  return Object.entries(world.shapes).map(([code, d]) => (
    <Path key={code} d={d} fill={fill} stroke={stroke} strokeWidth={line} />
  ));
});

/** Places on the world, drawn on the phone: no map service learns what is looked at. */
export function MapOf({ title, points = [], countries = [], ...measure }: MapView) {
  const t = useTranslations("views");
  const locale = useLocale();
  const theme = useTheme();
  const write = useWrite();
  const [wide, onLayout] = useWidth();
  const [x, y, width, height] = useMemo(() => framed(points, countries, world), [points, countries]);
  const unit = width / (wide || 340);
  const shade = shades(countries);
  const nameOf = useMemo(() => regionNames(locale), [locale]);
  const said = countries.map((c) =>
    [c.label ?? nameOf(c.code), c.value !== undefined && write(c.value, measure)].filter(Boolean).join(": "),
  );
  return (
    <Frame title={title}>
      <View
        onLayout={onLayout}
        accessible
        accessibilityRole="image"
        accessibilityLabel={[title ?? t("map"), ...points.map((p) => p.label), ...said].join(". ")}
        style={[styles.map, { aspectRatio: WORLD.width / WORLD.height, backgroundColor: theme.bg }]}
      >
        {wide > 0 && (
          <Svg
            width={wide}
            height={(wide * WORLD.height) / WORLD.width}
            viewBox={`${x} ${y} ${width} ${height}`}
          >
            <Land fill={theme.line} stroke={theme.surface} line={0.7 * unit} />
            {countries.map((c, i) => {
              const fill = mix(theme.chart[0]!, theme.surface, shade(c.value));
              const [shape, dot] = [world.shapes[c.code], world.dots[c.code]];
              if (shape)
                return <Path key={i} d={shape} fill={fill} stroke={theme.surface} strokeWidth={0.7 * unit} />;
              return dot && <Circle key={i} cx={dot[0]} cy={dot[1]} r={5 * unit} fill={fill} />;
            })}
            {points.map((p, i) => {
              const [cx, cy] = project(p.lat, p.lng);
              // Near the end of the map, the name goes on the other side of its place.
              const before = cx > x + width * 0.7;
              const name = {
                x: cx + (before ? -8 : 8) * unit,
                y: cy - 6 * unit,
                textAnchor: before ? ("end" as const) : ("start" as const),
                fontSize: 11.5 * unit,
                fontWeight: "600" as const,
                fill: theme.text,
              };
              return (
                <G key={i}>
                  <Circle cx={cx} cy={cy} r={10 * unit} fill={theme.accent} opacity={0.25} />
                  <Circle cx={cx} cy={cy} r={4.5 * unit} fill={theme.accent} />
                  {points.length <= 12 && (
                    <>
                      {/* A little of the background around the letters, under them. */}
                      <Ink {...name} stroke={theme.bg} strokeWidth={3 * unit} strokeLinejoin="round">
                        {p.label}
                      </Ink>
                      <Ink {...name}>{p.label}</Ink>
                    </>
                  )}
                </G>
              );
            })}
          </Svg>
        )}
      </View>
      {points.map((p, i) => (
        <View key={i} style={styles.place}>
          <View style={styles.grow}>
            <Text style={[styles.strong, { color: theme.text }]}>{p.label}</Text>
            {p.text && <Line style={{ color: theme.muted }}>{p.text}</Line>}
          </View>
          <Act label={t("openMap")} onPress={() => void Linking.openURL(mapLink(p)).catch(() => undefined)} />
        </View>
      ))}
      {said.length > 0 && (
        <Small>
          {said.slice(0, 12).join(" · ")}
          {said.length > 12 ? "…" : ""}
        </Small>
      )}
    </Frame>
  );
}

/** The name of a country from its code; the code itself where the phone does not know them. */
function regionNames(locale: string): (code: string) => string {
  try {
    const names = new Intl.DisplayNames(locale, { type: "region" });
    return (code) => names.of(code) ?? code;
  } catch {
    return (code) => code;
  }
}

/** Pictures of Files; one press shows a picture as large as the screen. */
export function Gallery({ title, items }: GalleryView) {
  const t = useTranslations("views");
  const theme = useTheme();
  const [open, setOpen] = useState<number | null>(null);
  const shown = open === null ? undefined : items[open];
  return (
    <Frame title={title} bare>
      <View style={styles.gallery}>
        {items.map((item, i) => (
          <Pressable
            key={i}
            accessibilityRole="button"
            accessibilityLabel={item.caption ? `${t("enlarge")}: ${item.caption}` : t("enlarge")}
            onPress={() => setOpen(i)}
            style={styles.picture}
          >
            <FilePicture id={item.file} alt={item.caption ?? ""} />
            {item.caption && <Small>{item.caption}</Small>}
          </Pressable>
        ))}
      </View>
      <Modal visible={!!shown} animationType="fade" onRequestClose={() => setOpen(null)}>
        <View style={[styles.large, { backgroundColor: theme.bg }]}>
          <View style={styles.place}>
            <Text style={[styles.strong, styles.grow, { color: theme.text }]}>
              {shown?.caption ?? title ?? t("picture")}
            </Text>
            <Act label={t("close")} onPress={() => setOpen(null)} />
          </View>
          {shown && <FilePicture id={shown.file} alt={shown.caption ?? ""} />}
        </View>
      </Modal>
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
  map: { width: "100%", overflow: "hidden", borderRadius: 8, direction: "ltr" },
  place: { flexDirection: "row", alignItems: "center", gap: 10 },
  grow: { flex: 1 },
  strong: { fontSize: 14, fontWeight: "600" },
  gallery: { flexDirection: "row", flexWrap: "wrap", gap: 10 },
  picture: { flexGrow: 1, flexBasis: "44%", gap: 4 },
  large: { flex: 1, padding: 16, paddingTop: 56, gap: 12 },
  color: { flexBasis: "29%", flexGrow: 1, maxWidth: "48%", gap: 3 },
  swatch: { height: 48, borderRadius: 10, borderWidth: StyleSheet.hairlineWidth },
});
