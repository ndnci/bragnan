/** A page while it is read (as on the web): its widgets in the order they are read, each with the outline of what it will show. */
import { useEffect, type ReactNode } from "react";
import { ScrollView, StyleSheet, View } from "react-native";
import { Stack } from "expo-router";
import { useQueryClient } from "@tanstack/react-query";
import { inOrder } from "@bragnan/client/grid";
import { isRound, shapeOf, shapeOfPage, type Waiting as Outline } from "@bragnan/client/pageShape";
import { keepShape, useChoices } from "@/phone";
import { isOwn, mayChange, type Page } from "@/pages";
import { useApp } from "@/state";
import { Icon } from "../icons";
import { Bone, Waiting } from "../Skeleton";
import { useTheme } from "../theme";
import { Text } from "../Text";
import { isKept } from "./History";
import { iconOf, PageMark, useTileName, useTone } from "./looks";

const styles = StyleSheet.create({
  body: { padding: 14 },
  page: { gap: 12 },
  top: { flexDirection: "row", alignItems: "center", gap: 10 },
  ways: { flex: 1, flexDirection: "row", alignItems: "center", justifyContent: "flex-end", gap: 8 },
  way: { width: 44, height: 44, alignItems: "center", justifyContent: "center" },
  tile: { borderWidth: 1, borderRadius: 18, padding: 14, gap: 8 },
  head: { flexDirection: "row", alignItems: "center", gap: 8, minHeight: 21 },
  name: { flex: 1, fontSize: 15, lineHeight: 21, fontWeight: "600" },
  drawn: { alignSelf: "stretch", gap: 12, paddingVertical: 4 },
  row: { gap: 8, paddingVertical: 6 },
  tight: { gap: 7 },
  middle: { alignItems: "center", gap: 10, paddingVertical: 10 },
  line: { flexDirection: "row", alignItems: "center", gap: 12 },
  grow: { flex: 1, gap: 10 },
  day: { flex: 1, alignItems: "center", gap: 6 },
  week: { flexDirection: "row", alignItems: "center", gap: 8 },
  cell: { flex: 1 },
});

/** Those that say what they are by themselves have no title, unless the person gave one. */
export const BARE = [
  "note",
  "clock",
  "ask",
  "timer",
  "image",
  "file",
  "media",
  "scene",
  "html",
  "month",
  "poll",
  "buttons",
];

/** A chart that is drawn round is kept with this after its kind. */
const ROUND = ":round";

/** The kinds of the widgets of a page, in the order they are read: none of its words. */
const kindsOf = (page: Pick<Page, "tiles">) =>
  inOrder(shapeOfPage(page.tiles)).map((tile) => (tile.round ? `${tile.kind}${ROUND}` : tile.kind));

/** Keeps the kinds of the widgets of a page, for the next time it is opened on this phone. */
export function useKeptShape(page: Page) {
  const kinds = kindsOf(page).join(" ");
  useEffect(() => {
    void keepShape(page.id, kinds ? kinds.split(" ") : []);
  }, [page.id, kinds]);
}

const lines = (widths: readonly number[], height = 12) =>
  widths.map((width, i) => <Bone key={i} width={`${width}%`} height={height} />);

const DRAWN: Record<Outline, ReactNode> = {
  rows: [62, 78, 48].map((width, i) => (
    <View key={i} style={styles.row}>
      <Bone width={`${width}%`} height={15} />
      <Bone width={`${width - 20}%`} height={11} />
    </View>
  )),
  figure: (
    <View style={styles.middle}>
      <Bone width="58%" height={44} round={12} />
      <Bone width="36%" height={12} />
    </View>
  ),
  weather: (
    <>
      <View style={styles.line}>
        <Bone width={44} height={44} round={22} />
        <View style={styles.grow}>
          <Bone width={80} height={26} round={8} />
          <Bone width="46%" height={10} />
        </View>
      </View>
      <View style={styles.line}>
        {Array.from({ length: 5 }, (_, i) => (
          <View key={i} style={styles.day}>
            <Bone width="70%" height={10} />
            <Bone width={20} height={20} round={10} />
            <Bone width="80%" height={10} />
          </View>
        ))}
      </View>
    </>
  ),
  bars: (
    <>
      <Bone width="46%" height={13} />
      {[78, 92, 44, 61, 30].map((width, i) => (
        <View key={i} style={styles.line}>
          <Bone width="16%" height={9} />
          <Bone width={`${width * 0.78}%`} height={20} round={4} />
        </View>
      ))}
    </>
  ),
  ring: (
    <>
      <Bone width="46%" height={13} />
      <View style={styles.line}>
        <Bone width={120} height={120} round={60} />
        <View style={styles.grow}>{lines([70, 82, 64, 76], 10)}</View>
      </View>
    </>
  ),
  grid: Array.from({ length: 5 }, (_, week) => (
    <View key={week} style={styles.week}>
      {Array.from({ length: 7 }, (_, day) => (
        <View key={day} style={styles.cell}>
          <Bone height={20} round={6} />
        </View>
      ))}
    </View>
  )),
  // A table is a list on a phone.
  table: [44, 52, 48, 40, 46].map((width, i) => (
    <View key={i} style={styles.tight}>
      <Bone width={`${width}%`} height={14} />
      <Bone width={`${width + 14}%`} height={10} />
    </View>
  )),
  text: lines([100, 92, 100, 40]),
  // Only the button that opens the question.
  ask: <Bone height={46} round={14} />,
  block: <Bone height={150} round={14} />,
};

/**
 * What a widget will show, while it is read: the outline of what takes its place, so that little moves when it comes.
 * `quiet` inside a page that is itself waiting: it breathes and is said once, by the page.
 */
export function TileSkeleton({ kind, round, quiet }: { kind: string; round?: boolean; quiet?: boolean }) {
  const drawn = (
    <View testID="tile-waiting" style={styles.drawn}>
      {DRAWN[shapeOf(kind, round)]}
    </View>
  );
  return quiet ? drawn : <Waiting>{drawn}</Waiting>;
}

/** A chart, by what its settings say of its outline. */
export const roundOf = (config: unknown) => isRound("chart", config);

interface Known {
  id: string;
  kind: string;
  round?: boolean;
  title?: string | null;
  colour?: string | null;
}

/** Three widgets of no kind: a page nothing is known of yet. */
const FIRST: Known[] = ["a", "b", "c"].map((id) => ({ id, kind: "" }));

/**
 * The page before it is read. What is already known of it is shown: its name, its mark and the names of its widgets when
 * the list of the pages was read, else the kinds its widgets had the last time on this phone.
 */
export function PageSkeleton({ id }: { id: string }) {
  const theme = useTheme();
  const qc = useQueryClient();
  const { instance } = useApp();
  const kept = useChoices()?.shapes[id];
  const known = qc.getQueryData<Page[]>(["pages", instance?.id, "list"])?.find((page) => page.id === id);
  const around = useTone()(known?.colour);
  const tone = useTone();
  const name = useTileName();
  // The buttons of the top, by what this person may do there: share, settings and add, then arrange.
  const ways = !known || isOwn(known) ? 3 : mayChange(known) ? 2 : 0;
  const tiles: Known[] = known
    ? inOrder(known.tiles).map((tile) => ({ ...tile, round: roundOf(tile.config) }))
    : kept?.length
      ? kept.map((kind, i) => ({ id: `${i}`, kind: kind.replace(ROUND, ""), round: kind.endsWith(ROUND) }))
      : FIRST;
  return (
    <ScrollView style={{ backgroundColor: theme.bg }} contentContainerStyle={styles.body}>
      <Stack.Screen options={{ title: known?.name ?? "", headerRight: undefined }} />
      <Waiting>
        <View testID="page-waiting" style={styles.page}>
          <View style={styles.top}>
            {known ? <PageMark page={known} size={40} /> : <Bone width={40} height={40} round={12} />}
            <View style={styles.ways}>
              {Array.from({ length: ways }, (_, i) => (
                <View key={i} style={styles.way}>
                  <Bone width={22} height={22} round={7} />
                </View>
              ))}
              {ways > 0 && <Bone width={104} height={40} round={14} />}
            </View>
          </View>
          {/* What the assistant changed is said above the widgets: its room is kept. */}
          {known?.undo && mayChange(known) && !isKept(known.undo) && <Bone height={138} round={18} />}
          {tiles.map((tile) => {
            const said = known?.tiles.find((one) => one.id === tile.id);
            const headed = !!tile.kind && (!!tile.title || !BARE.includes(tile.kind));
            return (
              <View
                key={tile.id}
                style={[styles.tile, { backgroundColor: theme.surface, borderColor: theme.line }]}
              >
                {headed && (
                  <View style={styles.head}>
                    <Icon name={iconOf(tile.kind)} color={tone(tile.colour, around)} size={18} />
                    {said ? (
                      <Text numberOfLines={1} style={[styles.name, { color: theme.text }]}>
                        {name(said)}
                      </Text>
                    ) : (
                      <Bone width="38%" height={13} />
                    )}
                  </View>
                )}
                <TileSkeleton quiet kind={tile.kind} round={tile.round} />
              </View>
            );
          })}
        </View>
      </Waiting>
    </ScrollView>
  );
}
