/**
 * The pictures of a conversation: the ones sent, the ones of an answer. All of them come from the instance, with this
 * phone's access, which stays out of their addresses; those of web pages too, so that no site is asked for anything
 * by this phone.
 */
import { useQuery } from "@tanstack/react-query";
import { siteOf } from "@bragnan/client/views";
import { unwrap } from "@bragnan/sdk";
import { type ReactNode, useEffect, useRef, useState } from "react";
import {
  FlatList,
  Image,
  Linking,
  Modal,
  Pressable,
  type StyleProp,
  StyleSheet,
  useWindowDimensions,
  View,
  type ViewStyle,
} from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useFormatter, useTranslations } from "use-intl";
import { keepPicture } from "@/native";
import { useApp } from "@/state";
import { Act } from "./answer/parts";
import { FileNumber } from "./FileNumber";
import { Icon } from "./icons";
import { Badge } from "./kit";
import { useTheme } from "./theme";
import { Text } from "@/ui/Text";

const open = (url: string) => void Linking.openURL(url).catch(() => undefined);

/** A picture of Files, or one of a page the assistant read. */
export interface Shown {
  file?: string;
  /** Its path on the instance, after `/api/v1/`. */
  path?: string;
  caption?: string;
  /** The page it comes from. */
  link?: string;
}

/** The path, on the instance, of a picture of a web page shown in the answer of a request. */
export const webPicture = (runId: string, address: string) =>
  `runs/${runId}/picture?url=${encodeURIComponent(address)}`;

/** Where this phone has a picture of the instance, once it has it; `refused` when the instance does not give it. */
export function useSource(path: string | undefined) {
  const { session, instance } = useApp();
  const asked = useQuery({
    queryKey: ["picture", instance?.id, path],
    queryFn: () => keepPicture(session!, path!),
    enabled: !!session && !!path,
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
  });
  return { source: asked.data ? { uri: asked.data } : null, refused: asked.isError };
}

/** The small copy of a file, then the file itself when it has none, then its name. */
const pathsOf = ({ file, path }: Shown, small: boolean) =>
  file ? [...(small ? [`files/${file}/picture`] : []), `files/${file}/content`] : path ? [path] : [];

/** What a conversation keeps of a file that was deleted for good, where it was: its name and the day. */
function Gone({ file, name, at }: { file: string; name: string; at?: string }) {
  const t = useTranslations("shared.fileNotes");
  const format = useFormatter();
  const theme = useTheme();
  const { api, instance } = useApp();
  const { data } = useQuery({
    queryKey: ["gone-file", instance?.id, file],
    enabled: !!api && !at,
    retry: false,
    staleTime: Infinity,
    queryFn: () => unwrap(api!.GET("/api/v1/files/{id}/gone", { params: { path: { id: file } } })),
  });
  const day = at ?? data?.deleted_at;
  return (
    <View style={[styles.gone, { borderColor: theme.line }]}>
      <Text style={[styles.goneName, { color: theme.muted }]}>{data?.name ?? name}</Text>
      <Badge icon="trash" tone="danger">
        {day ? t("deletedOn", { date: format.dateTime(new Date(day), { dateStyle: "medium" }) }) : t("gone")}
      </Badge>
    </View>
  );
}

/** `filling`: it fills its frame, cut at its edges. `whole`: all of it, as large as its frame. */
export function Picture({
  picture,
  small = false,
  fit,
}: {
  picture: Shown;
  small?: boolean;
  fit?: "filling" | "whole";
}) {
  const theme = useTheme();
  const paths = pathsOf(picture, small);
  const [tried, setTried] = useState(0);
  const [ratio, setRatio] = useState(1.5);
  const { source, refused } = useSource(paths[tried]);
  const caption = picture.caption ?? "";
  if (picture.file && (refused || tried >= paths.length)) return <Gone file={picture.file} name={caption} />;
  if (refused || tried >= paths.length)
    return <Text style={[styles.alt, { color: theme.muted }]}>{caption}</Text>;
  if (!source) return null;
  return (
    <Image
      accessibilityLabel={caption}
      alt={caption}
      source={source}
      resizeMode={fit === "filling" ? "cover" : "contain"}
      style={fit ? styles.filling : [styles.picture, { aspectRatio: ratio }]}
      onLoad={({ nativeEvent: { source: its } }) => {
        if (its.width > 0 && its.height > 0) setRatio(its.width / its.height);
      }}
      onError={() => setTried((n) => n + 1)}
    />
  );
}

/** A small picture: a press shows it as large as the screen. */
function Small({
  picture,
  onPress,
  style,
}: {
  picture: Shown;
  onPress: () => void;
  style: StyleProp<ViewStyle>;
}) {
  const t = useTranslations("views");
  const theme = useTheme();
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={picture.caption ? `${t("enlarge")}: ${picture.caption}` : t("enlarge")}
      onPress={onPress}
      style={[styles.frame, { backgroundColor: theme.line }, style]}
    >
      <Picture picture={picture} small fit="filling" />
    </Pressable>
  );
}

function Caption({ children }: { children: ReactNode }) {
  const theme = useTheme();
  return <Text style={[styles.caption, { color: theme.muted }]}>{children}</Text>;
}

/** Which of the pictures side by side is in sight: asked of the list, whose offsets run the other way in Arabic. */
const IN_SIGHT = { itemVisiblePercentThreshold: 60 };
function useInSight(first: number) {
  const [at, setAt] = useState(first);
  const moved = useRef(({ viewableItems }: { viewableItems: { index?: number | null }[] }) => {
    const now = viewableItems[0]?.index;
    if (now !== null && now !== undefined) setAt(now);
  });
  return [at, moved.current] as const;
}

/** One picture as large as the screen, and the others on its sides, moved with a finger. */
function Viewer({
  pictures,
  first,
  onClose,
}: {
  pictures: readonly Shown[];
  first: number;
  onClose: () => void;
}) {
  const t = useTranslations("views");
  const theme = useTheme();
  const { width } = useWindowDimensions();
  const edges = useSafeAreaInsets();
  const [at, moved] = useInSight(first);
  const shown = pictures[at];
  return (
    <Modal visible animationType="fade" onRequestClose={onClose}>
      <View
        style={[
          styles.viewer,
          { backgroundColor: theme.bg, paddingTop: edges.top + 8, paddingBottom: edges.bottom + 12 },
        ]}
      >
        <View style={styles.head}>
          <Text numberOfLines={2} style={[styles.title, { color: theme.text }]}>
            {shown?.caption ?? t("picture")}
          </Text>
          <Act label={t("close")} onPress={onClose} />
        </View>
        <FlatList
          // Its pages have another width once the phone is turned.
          key={width}
          horizontal
          pagingEnabled
          data={pictures as Shown[]}
          keyExtractor={(_, i) => String(i)}
          initialScrollIndex={at}
          getItemLayout={(_, i) => ({ length: width, offset: width * i, index: i })}
          onViewableItemsChanged={moved}
          viewabilityConfig={IN_SIGHT}
          showsHorizontalScrollIndicator={false}
          windowSize={3}
          renderItem={({ item }) => (
            <View style={[styles.page, { width }]}>
              <Picture picture={item} fit="whole" />
            </View>
          )}
          style={styles.pages}
        />
        <View style={styles.under}>
          {pictures.length > 1 && (
            <Text accessibilityLiveRegion="polite" style={[styles.count, { color: theme.muted }]}>
              {t("pictureAt", { at: at + 1, total: pictures.length })}
            </Text>
          )}
          {shown?.link && (
            <Text
              accessibilityRole="link"
              onPress={() => open(shown.link!)}
              style={[styles.link, { color: theme.accent }]}
            >
              {siteOf(shown.link)}
            </Text>
          )}
        </View>
      </View>
    </Modal>
  );
}

/** What opens the pictures of a list, one of them first. */
export function useViewer(pictures: readonly Shown[]) {
  const [first, setFirst] = useState<number | null>(null);
  return {
    show: setFirst,
    viewer: first !== null && <Viewer pictures={pictures} first={first} onClose={() => setFirst(null)} />,
  };
}

/** A picture on its own, among the words of an answer. */
export function Enlargeable({ file, alt }: { file: string; alt: string }) {
  const t = useTranslations("views");
  const picture = { file, caption: alt || undefined };
  const { show, viewer } = useViewer([picture]);
  return (
    <>
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={alt ? `${t("enlarge")}: ${alt}` : t("enlarge")}
        onPress={() => show(0)}
      >
        <Picture picture={picture} />
      </Pressable>
      {viewer}
    </>
  );
}

/** All at a glance, two on a line. */
export function Grid({ pictures }: { pictures: readonly Shown[] }) {
  const { show, viewer } = useViewer(pictures);
  return (
    <View style={styles.grid}>
      {pictures.map((p, i) => (
        <View key={i} style={styles.cell}>
          <Small picture={p} onPress={() => show(i)} style={styles.square} />
          {p.caption && <Caption>{p.caption}</Caption>}
        </View>
      ))}
      {viewer}
    </View>
  );
}

const GAP = 10;

/** One after the other: the next one shows its edge, so that it is seen that there are more. */
export function Carousel({ pictures }: { pictures: readonly Shown[] }) {
  const t = useTranslations("views");
  const theme = useTheme();
  const [room, setRoom] = useState(0);
  const [at, moved] = useInSight(0);
  const { show, viewer } = useViewer(pictures);
  const one = Math.min(320, room * (pictures.length > 1 ? 0.84 : 1));
  return (
    <View onLayout={(e) => setRoom(e.nativeEvent.layout.width)} style={styles.carousel}>
      {room > 0 && (
        <FlatList
          horizontal
          data={pictures as Shown[]}
          keyExtractor={(_, i) => String(i)}
          snapToInterval={one + GAP}
          decelerationRate="fast"
          showsHorizontalScrollIndicator={false}
          onViewableItemsChanged={moved}
          viewabilityConfig={IN_SIGHT}
          contentContainerStyle={styles.row}
          renderItem={({ item, index }) => (
            <View style={{ width: one }}>
              <Small picture={item} onPress={() => show(index)} style={styles.wide} />
              {item.caption && <Caption>{item.caption}</Caption>}
            </View>
          )}
        />
      )}
      {pictures.length > 1 && (
        <Text style={[styles.count, { color: theme.muted }]}>
          {t("pictureAt", { at: at + 1, total: pictures.length })}
        </Text>
      )}
      {viewer}
    </View>
  );
}

const drawingOf = (mime: string) =>
  mime.startsWith("video/") ? "movie" : mime.startsWith("audio/") ? "music" : "file";

/**
 * The files sent with a request, under it: its pictures small, the others by their name, opened in Files. `names`: of a
 * request sent from here, none means that nothing is asked; unknown for one opened later.
 */
export function Sent({ runId, names }: { runId: string; names?: string[] }) {
  const t = useTranslations("shared.run");
  const theme = useTheme();
  const { api, session } = useApp();
  const { data } = useQuery({
    queryKey: ["sent-files", session?.instance.id, runId],
    enabled: !!api && names?.length !== 0,
    // They were sent: only one that is deleted changes them.
    staleTime: 5 * 60_000,
    queryFn: async () => {
      const run = await unwrap(api!.GET("/api/v1/runs/{id}", { params: { path: { id: runId } } }));
      return { files: run.files ?? null, sent: run.attachments ?? [] };
    },
  });
  const files = data?.files;
  // The place it was sent in, which is also what the assistant was told: one deleted since keeps its number.
  const badge = (at: number, of: number, style?: StyleProp<ViewStyle>) =>
    of > 1 && at >= 0 && <FileNumber n={at + 1} label={t("fileNumber", { n: at + 1 })} style={style} />;
  const sent = data?.sent ?? [];
  const pictures = (files ?? [])
    .filter((f) => !f.gone && f.mime.startsWith("image/"))
    .map((f): Shown => ({ file: f.id, caption: f.name }));
  const others = (files ?? []).filter((f) => !f.gone && !f.mime.startsWith("image/"));
  const gone = (files ?? []).filter((f) => f.gone);
  const { show, viewer } = useViewer(pictures);
  if (names?.length === 0) return null;
  const name = [styles.sentName, { color: theme.text }];
  const chip = [styles.sentFile, { backgroundColor: theme.surface, borderColor: theme.line }];
  if (!files)
    return names ? (
      <View style={styles.sent}>
        {names.map((n, i) => (
          <View key={`${n}-${i}`} style={chip}>
            <Icon name="file" color={theme.muted} size={18} />
            <Text numberOfLines={2} style={name}>
              {n}
            </Text>
            {badge(i, names.length)}
          </View>
        ))}
      </View>
    ) : null;
  return (
    <>
      {pictures.length > 0 && (
        <View style={styles.sent}>
          {pictures.map((p, i) => (
            <View key={p.file}>
              <Small
                picture={p}
                onPress={() => show(i)}
                style={pictures.length === 1 ? styles.sentAlone : styles.sentOne}
              />
              {badge(sent.indexOf(p.file!), sent.length, styles.sentNumber)}
            </View>
          ))}
        </View>
      )}
      {others.length > 0 && (
        <View style={styles.sent}>
          {others.map((f) => (
            <Pressable
              key={f.id}
              accessibilityRole="link"
              accessibilityLabel={f.name}
              hitSlop={4}
              // The phone has no Files of its own: the app opens there.
              onPress={() => session && open(`${session.instance.url}/files/${f.id}`)}
              style={chip}
            >
              <Icon name={drawingOf(f.mime)} color={theme.accent} size={18} />
              <Text numberOfLines={2} style={name}>
                {f.name}
              </Text>
              {badge(sent.indexOf(f.id), sent.length)}
            </Pressable>
          ))}
        </View>
      )}
      {gone.length > 0 && (
        <View style={styles.sent}>
          {gone.map((f) => (
            <View key={f.id} style={styles.sentGone}>
              <Gone file={f.id} name={f.name} at={f.deleted_at ?? undefined} />
              {badge(sent.indexOf(f.id), sent.length)}
            </View>
          ))}
        </View>
      )}
      {viewer}
    </>
  );
}

const styles = StyleSheet.create({
  sentGone: { flexDirection: "row", alignItems: "center", gap: 6, maxWidth: "100%" },
  alt: { fontSize: 14, lineHeight: 20, padding: 8 },
  gone: {
    // Beside its number, which stays on the screen.
    flexShrink: 1,
    alignSelf: "flex-start",
    gap: 4,
    maxWidth: "100%",
    paddingHorizontal: 10,
    paddingVertical: 6,
    borderWidth: 1,
    borderStyle: "dashed",
    borderRadius: 10,
  },
  goneName: { fontSize: 14, lineHeight: 20 },
  picture: { width: "100%", maxHeight: 420, borderRadius: 10 },
  filling: { width: "100%", height: "100%" },
  frame: { overflow: "hidden", borderRadius: 14, justifyContent: "center" },
  caption: { marginTop: 4, fontSize: 13, lineHeight: 18 },
  viewer: { flex: 1, gap: 8 },
  head: { flexDirection: "row", alignItems: "center", gap: 12, paddingHorizontal: 16 },
  title: { flex: 1, fontSize: 16, lineHeight: 22, fontWeight: "600" },
  pages: { flex: 1 },
  page: { flex: 1, justifyContent: "center", paddingHorizontal: 8 },
  under: { minHeight: 24, flexDirection: "row", justifyContent: "center", alignItems: "center", gap: 16 },
  count: { fontSize: 14, textAlign: "center", fontVariant: ["tabular-nums"] },
  link: { fontSize: 14, textDecorationLine: "underline" },
  grid: { flexDirection: "row", flexWrap: "wrap", gap: GAP },
  cell: { flexBasis: "46%", flexGrow: 1, maxWidth: "50%" },
  square: { width: "100%", aspectRatio: 1 },
  carousel: { gap: 8 },
  row: { gap: GAP },
  wide: { width: "100%", aspectRatio: 4 / 3 },
  sent: {
    alignSelf: "flex-end",
    flexDirection: "row",
    flexWrap: "wrap",
    justifyContent: "flex-end",
    gap: 6,
    maxWidth: "85%",
  },
  sentNumber: { position: "absolute", bottom: 5, end: 5 },
  sentOne: { width: 96, height: 96 },
  sentAlone: { width: 200, height: 150 },
  sentFile: {
    maxWidth: "100%",
    flexDirection: "row",
    alignItems: "center",
    gap: 8,
    borderWidth: 1,
    borderRadius: 12,
    paddingHorizontal: 12,
    paddingVertical: 9,
  },
  sentName: { flexShrink: 1, fontSize: 14, lineHeight: 19 },
});
