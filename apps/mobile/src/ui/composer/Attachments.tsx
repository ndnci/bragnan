/** The files of the message being written, as small squares above the words. */
import { useRef, useState, type ComponentRef } from "react";
import { Image, Modal, Pressable, ScrollView, StyleSheet, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useTranslations } from "use-intl";
import { characters, viewOf, type DraftItem } from "@bragnan/client/draft";
import type { PhoneFile } from "@/attach";
import { Icon } from "../icons";
import { Picture } from "../pictures";
import { FileNumber } from "../FileNumber";
import { Button } from "../kit";
import { Sheet } from "../Sheet";
import { useTheme } from "../theme";
import { Text } from "@/ui/Text";

type Item = DraftItem<PhoneFile>;

/** Characters of a text shown before it is sent: the rest is sent, not drawn. */
const SHOWN = 20_000;

export function Attachments({
  items,
  onRemove,
  onInsert,
}: {
  items: Item[];
  onRemove: (item: Item) => void;
  /** Puts a pasted text back in the message. */
  onInsert: (item: Item) => void;
}) {
  const t = useTranslations("shared.composer.attachments");
  const tp = useTranslations("pick");
  const theme = useTheme();
  const { top } = useSafeAreaInsets();
  const row = useRef<ComponentRef<typeof ScrollView>>(null);
  // What was opened stays while its screen closes.
  const [viewed, setViewed] = useState<{ item: Item; open: boolean } | null>(null);
  const close = () => setViewed((v) => v && { ...v, open: false });
  const text = viewed?.item.text;
  return (
    <>
      <ScrollView
        ref={row}
        horizontal
        showsHorizontalScrollIndicator={false}
        keyboardShouldPersistTaps="handled"
        accessibilityLabel={t("list")}
        contentContainerStyle={styles.row}
        // The last one added is in sight.
        onContentSizeChange={() => row.current?.scrollToEnd({ animated: true })}
      >
        {items.map((item, i) => (
          <Tile
            key={item.key}
            item={item}
            number={items.length > 1 ? i + 1 : null}
            onView={() => setViewed({ item, open: true })}
            onRemove={() => onRemove(item)}
            onInsert={() => onInsert(item)}
          />
        ))}
      </ScrollView>
      {viewed && text === undefined && (
        <Modal
          visible={viewed.open}
          transparent
          statusBarTranslucent
          navigationBarTranslucent
          animationType="fade"
          onRequestClose={close}
        >
          <Pressable
            accessibilityRole="button"
            accessibilityLabel={tp("close")}
            style={styles.large}
            onPress={close}
          >
            {viewed.item.sent ? (
              <Picture picture={{ file: viewed.item.sent, caption: viewed.item.label }} fit="whole" />
            ) : (
              <Image
                source={{ uri: viewed.item.file.uri }}
                accessibilityLabel={viewed.item.label}
                resizeMode="contain"
                style={styles.whole}
              />
            )}
            <View style={[styles.leave, { top: top + 10 }]}>
              <Icon name="close" color="#ffffff" size={24} />
            </View>
          </Pressable>
        </Modal>
      )}
      {viewed && text !== undefined && (
        <Sheet open={viewed.open} title={viewed.item.label} close={tp("close")} onClose={close}>
          <ScrollView style={styles.text}>
            <Text selectable style={{ color: theme.text, fontSize: 15, lineHeight: 22 }}>
              {text.slice(0, SHOWN)}
            </Text>
            {text.length > SHOWN && (
              <Text style={{ color: theme.muted, fontSize: 13, marginTop: 8 }}>{t("cut")}</Text>
            )}
          </ScrollView>
        </Sheet>
      )}
    </>
  );
}

function Tile({
  item,
  number,
  onView,
  onRemove,
  onInsert,
}: {
  item: Item;
  /** Its place among several: what the message can call it. */
  number: number | null;
  onView: () => void;
  onRemove: () => void;
  onInsert: () => void;
}) {
  const t = useTranslations("shared.composer");
  const theme = useTheme();
  /** A picture this phone cannot draw is shown as a file. */
  const [broken, setBroken] = useState(false);
  const pasted = item.text !== undefined;
  const image = (item.sent ? item.file.type.startsWith("image/") : viewOf(item.file) === "image") && !broken;
  return (
    <View
      style={[
        styles.tile,
        { borderColor: theme.line, backgroundColor: theme.bg },
        pasted ? styles.pasted : image ? styles.image : styles.file,
      ]}
    >
      <Pressable
        accessibilityRole={image || pasted ? "button" : "text"}
        accessibilityLabel={image || pasted ? t("attachments.viewNamed", { name: item.label }) : item.label}
        disabled={!image && !pasted}
        onPress={onView}
        style={styles.open}
      >
        {image && item.sent ? (
          <Picture picture={{ file: item.sent, caption: item.label }} small fit="filling" />
        ) : image ? (
          <Image source={{ uri: item.file.uri }} onError={() => setBroken(true)} style={styles.picture} />
        ) : (
          <View style={styles.about}>
            <Icon name="file" color={theme.muted} size={20} />
            <Text numberOfLines={1} ellipsizeMode="middle" style={[styles.name, { color: theme.text }]}>
              {item.label}
            </Text>
            {pasted && (
              <Text numberOfLines={1} style={[styles.name, { color: theme.muted }]}>
                {t("attachments.characters", { count: characters(item.text!) })}
              </Text>
            )}
          </View>
        )}
      </Pressable>
      {pasted && (
        <View style={[styles.insert, number !== null && styles.beside]}>
          <Button
            small
            kind="plain"
            label={t("attachments.insert")}
            accessibilityLabel={t("attachments.insertNamed", { name: item.label })}
            onPress={onInsert}
          />
        </View>
      )}
      <Pressable
        accessibilityRole="button"
        accessibilityLabel={t("remove", { name: item.label })}
        hitSlop={8}
        onPress={onRemove}
        style={[styles.away, { backgroundColor: theme.surface, borderColor: theme.line }]}
      >
        <Icon name="close" color={theme.text} size={13} />
      </Pressable>
      {number !== null && (
        <FileNumber n={number} label={t("attachments.numberHint", { n: number })} style={styles.number} />
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  row: { gap: 8, paddingHorizontal: 5, paddingBottom: 4 },
  tile: { height: 74, borderWidth: 1, borderRadius: 14, overflow: "hidden", flexDirection: "row" },
  image: { width: 74 },
  file: { width: 132 },
  pasted: { width: 216 },
  open: { flex: 1 },
  picture: { width: "100%", height: "100%" },
  about: { flex: 1, justifyContent: "center", gap: 3, paddingHorizontal: 9, paddingEnd: 24 },
  name: { fontSize: 12, lineHeight: 15 },
  insert: { justifyContent: "flex-end", padding: 6 },
  beside: { paddingEnd: 30 },
  number: { position: "absolute", bottom: 4, end: 4 },
  away: {
    position: "absolute",
    top: 4,
    end: 4,
    width: 22,
    height: 22,
    borderRadius: 11,
    borderWidth: StyleSheet.hairlineWidth,
    alignItems: "center",
    justifyContent: "center",
  },
  large: { flex: 1, backgroundColor: "#000d", justifyContent: "center" },
  whole: { width: "100%", height: "100%" },
  leave: { position: "absolute", end: 18 },
  text: { flexGrow: 0 },
});
