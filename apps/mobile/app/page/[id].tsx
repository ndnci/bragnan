/** One page (ADR-0260): its tiles one under the other, in the order they are read, and the ways to arrange them. */
import { useState } from "react";
import { Alert, Pressable, RefreshControl, ScrollView, StyleSheet, View } from "react-native";
import { Stack, useLocalSearchParams } from "expo-router";
import { useTranslations } from "use-intl";
import { inOrder, reordered } from "@bragnan/client/grid";
import { MOST_TILES } from "@bragnan/client/pages";
import { useSeen } from "@/board";
import {
  isOwn,
  mayChange,
  useArrange,
  usePage,
  useRemoveTile,
  useSetPicture,
  type Page,
  type PageTile,
} from "@/pages";
import { useFailure } from "@/ui/failure";
import { Icon } from "@/ui/icons";
import { Actions, Button, IconButton, Note, Notice, Screen } from "@/ui/kit";
import { Behind, behindPath } from "@/ui/pages/Behind";
import { iconOf, PageMark, useTileName, useTone } from "@/ui/pages/looks";
import { PageForm } from "@/ui/pages/PageForm";
import { TileBody, useWayTo } from "@/ui/pages/Tile";
import { SharePage } from "@/ui/pages/SharePage";
import { TileForm } from "@/ui/pages/TileForm";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

/** Those that say what they are by themselves have no title, unless the person gave one. */
const BARE = ["note", "clock", "ask", "timer", "image", "month", "file"];

export default function OnePage() {
  const { id } = useLocalSearchParams<{ id: string }>();
  const t = useTranslations("shared.pages");
  const failure = useFailure();
  const page = usePage(id);
  // Being told that it is shared has nothing left to say.
  useSeen("page", id);
  const [form, setForm] = useState(false);
  const [sharing, setSharing] = useState(false);
  /** The form of a tile: a new one, or the one that is changed. */
  const [tile, setTile] = useState<PageTile | "new" | null>(null);
  if (!page.data)
    return (
      <Screen>
        <Stack.Screen options={{ title: "" }} />
        {page.isError ? <Notice tone="danger">{failure(page.error)}</Notice> : <SkeletonRows />}
      </Screen>
    );
  if (form)
    return (
      <>
        <Stack.Screen options={{ title: t("form.edit") }} />
        <PageForm page={page.data} onClose={() => setForm(false)} onSaved={() => setForm(false)} />
      </>
    );
  if (sharing)
    return (
      <>
        <Stack.Screen
          options={{
            title: t("share.title", { name: page.data.name }),
            headerRight: () => <Button kind="plain" label={t("done")} onPress={() => setSharing(false)} />,
          }}
        />
        <SharePage page={page.data} />
      </>
    );
  if (tile)
    return (
      <>
        <Stack.Screen options={{ title: t(tile === "new" ? "tile.add" : "tile.change") }} />
        <TileForm page={page.data} tile={tile === "new" ? undefined : tile} onClose={() => setTile(null)} />
      </>
    );
  return (
    <Opened
      page={page.data}
      refreshing={page.isRefetching}
      onRefresh={() => void page.refetch()}
      onForm={() => setForm(true)}
      onShare={() => setSharing(true)}
      onTile={setTile}
    />
  );
}

function Opened({
  page,
  refreshing,
  onRefresh,
  onForm,
  onShare,
  onTile,
}: {
  page: Page;
  refreshing: boolean;
  onRefresh: () => void;
  onForm: () => void;
  onShare: () => void;
  onTile: (tile: PageTile | "new") => void;
}) {
  const t = useTranslations("shared.pages");
  const theme = useTheme();
  const failure = useFailure();
  const around = useTone()(page.colour);
  const arrange = useArrange(page.id);
  const remove = useRemoveTile(page.id);
  const [asked, setArranging] = useState(false);
  const changes = mayChange(page);
  const arranging = asked && changes;
  const order = inOrder(page.tiles);
  const full = order.length >= MOST_TILES;
  const name = useTileName();
  const picture = useSetPicture();
  const failed = arrange.error ?? remove.error ?? picture.error;
  const step = (tile: PageTile, by: -1 | 1) => arrange.mutate(reordered(page.tiles, tile.id, by));
  const takeAway = (tile: PageTile) =>
    Alert.alert(t("sure.pageTile.title", { name: name(tile) }), t("sure.pageTile.what"), [
      { text: t("cancel"), style: "cancel" },
      { text: t("sure.pageTile.do"), style: "destructive", onPress: () => remove.mutate(tile.id) },
    ]);
  const path = behindPath(page);
  // What is said around the widgets has a surface of its own over a picture.
  const over = path ? [styles.over, { backgroundColor: theme.surface, borderColor: theme.line }] : undefined;
  return (
    <View style={[styles.screen, { backgroundColor: theme.bg }]}>
      {path && page.picture && <Behind path={path} looks={page.picture} />}
      <ScrollView
        contentContainerStyle={styles.body}
        refreshControl={<RefreshControl refreshing={refreshing} onRefresh={onRefresh} />}
      >
        <Stack.Screen options={{ title: page.name }} />
        <View style={[styles.top, over]}>
          <PageMark page={page} size={40} />
          <View style={styles.ways}>
            {isOwn(page) && !arranging && (
              <IconButton icon="share" label={t("share.open")} onPress={onShare} />
            )}
            {/* Three of them only fit on one line as their icons, as on a narrow screen of the web. */}
            {arranging ? (
              <>
                <IconButton icon="settings" label={t("form.edit")} onPress={onForm} />
                <IconButton
                  icon="plus"
                  tone="accent"
                  label={t("tile.add")}
                  disabled={full}
                  onPress={() => onTile("new")}
                />
              </>
            ) : (
              changes && (
                <Button
                  small
                  kind="neutral"
                  icon="plus"
                  label={t("tile.add")}
                  disabled={full}
                  onPress={() => onTile("new")}
                />
              )
            )}
            {changes && order.length > 0 && (
              <Button
                small
                kind={arranging ? "primary" : "neutral"}
                icon={arranging ? "check" : "pencil"}
                label={t(arranging ? "done" : "arrange")}
                accessibilityHint={arranging ? undefined : t("arrangeInfo")}
                onPress={() => setArranging(!arranging)}
              />
            )}
          </View>
        </View>
        {page.owner && (
          <View style={over}>
            <Note>{t(changes ? "share.changing" : "share.seeing", { name: page.owner })}</Note>
          </View>
        )}
        {full && changes && (
          <View style={over}>
            <Note>{t("fullPage", { max: MOST_TILES })}</Note>
          </View>
        )}
        {page.picture?.gone && changes && (
          <>
            <Notice>{t("behind.gone")}</Notice>
            <Actions>
              <Button small kind="light" label={t("behind.another")} onPress={onForm} />
              <Button
                small
                kind="neutral"
                label={t("behind.off")}
                busy={picture.isPending}
                onPress={() => picture.mutate({ id: page.id, change: null })}
              />
            </Actions>
          </>
        )}
        {failed && <Notice tone="danger">{failure(failed)}</Notice>}
        {order.length === 0 && (
          <View style={over}>
            <Note>{t(changes ? "empty" : "emptySeen")}</Note>
          </View>
        )}
        {order.map((tile, i) => (
          <Tile
            key={tile.id}
            tile={tile}
            name={name(tile)}
            around={around}
            arranging={arranging}
            busy={arrange.isPending}
            onUp={i > 0 ? () => step(tile, -1) : undefined}
            onDown={i < order.length - 1 ? () => step(tile, 1) : undefined}
            onEdit={() => onTile(tile)}
            onRemove={() => takeAway(tile)}
          />
        ))}
      </ScrollView>
    </View>
  );
}

function Tile({
  tile,
  name,
  around,
  arranging,
  busy,
  onUp,
  onDown,
  onEdit,
  onRemove,
}: {
  tile: PageTile;
  name: string;
  around: string;
  arranging: boolean;
  busy: boolean;
  onUp?: () => void;
  onDown?: () => void;
  onEdit: () => void;
  onRemove: () => void;
}) {
  const t = useTranslations("shared.pages.tile");
  const theme = useTheme();
  const tone = useTone()(tile.colour, around);
  const go = useWayTo(tile);
  const headed = arranging || !!tile.title || !BARE.includes(tile.kind);
  return (
    <View style={[styles.tile, { backgroundColor: theme.surface, borderColor: theme.line }]}>
      {headed && (
        <View style={styles.head}>
          <Icon name={iconOf(tile.kind)} color={tone} size={18} />
          <Text accessibilityRole="header" numberOfLines={1} style={[styles.name, { color: theme.text }]}>
            {name}
          </Text>
          {!arranging && go && (
            <Pressable
              accessibilityRole="button"
              accessibilityLabel={t("open", { name })}
              hitSlop={8}
              onPress={go}
            >
              <Icon name="next" color={theme.muted} size={20} />
            </Pressable>
          )}
          {arranging && (
            <View style={styles.tools}>
              <IconButton
                icon="up"
                label={t("up", { name })}
                disabled={!onUp || busy}
                onPress={() => onUp?.()}
              />
              <IconButton
                icon="down"
                label={t("down", { name })}
                disabled={!onDown || busy}
                onPress={() => onDown?.()}
              />
              <IconButton icon="pencil" label={t("edit", { name })} onPress={onEdit} />
              <IconButton icon="trash" tone="danger" label={t("remove", { name })} onPress={onRemove} />
            </View>
          )}
        </View>
      )}
      {/* While the page is arranged, a tile is moved, never used. */}
      {!arranging && <TileBody tile={tile} tone={tone} />}
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1 },
  over: { borderWidth: 1, borderRadius: 18, paddingHorizontal: 12, paddingVertical: 8 },
  body: { padding: 14, gap: 12 },
  top: { flexDirection: "row", alignItems: "center", gap: 10 },
  ways: {
    flex: 1,
    flexDirection: "row",
    flexWrap: "wrap",
    alignItems: "center",
    justifyContent: "flex-end",
    gap: 8,
  },
  tile: { borderWidth: 1, borderRadius: 18, padding: 14, gap: 8 },
  head: { flexDirection: "row", alignItems: "center", gap: 8 },
  name: { flex: 1, fontSize: 15, lineHeight: 21, fontWeight: "600" },
  tools: { flexDirection: "row", marginRight: -8 },
});
