/** How a device is called in this home, its room, and whether it is shown: nothing of it changes in its system. */
import { useState } from "react";
import { Pressable, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { roomNames, type HomeDevice } from "@bragnan/client/home";
import { useArrangeDevice } from "@/home";
import { useFailure } from "../failure";
import { Icon } from "../icons";
import { Actions, Button, Field, Note, Notice, Toggle } from "../kit";
import { Pick } from "../Pick";
import { mix, useTheme } from "../theme";
import { Text } from "../Text";
import { iconOf } from "./DeviceCard";

/** A device while the home is arranged: pressing it opens what can be changed, and commands nothing. */
export function ArrangeCard({ device, onOpen }: { device: HomeDevice; onOpen: () => void }) {
  const t = useTranslations("shared.homes.device");
  const theme = useTheme();
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={t("open", { name: device.name })}
      onPress={onOpen}
      style={({ pressed }) => [
        styles.card,
        { borderColor: theme.line, opacity: pressed || device.hidden ? 0.55 : 1 },
      ]}
    >
      <View style={[styles.mark, { backgroundColor: mix(theme.accent, theme.surface, 0.16) }]}>
        <Icon name={iconOf(device)} size={18} color={theme.accent} />
      </View>
      <View style={styles.words}>
        <Text numberOfLines={2} style={[styles.name, { color: theme.text }]}>
          {device.name}
        </Text>
        {device.hidden && <Note>{t("hidden")}</Note>}
      </View>
    </Pressable>
  );
}

export function ArrangeDevice({
  home,
  device,
  devices,
  onDone,
}: {
  home: string;
  device: HomeDevice;
  /** Those of the home: the rooms there are. */
  devices: readonly HomeDevice[];
  onDone: () => void;
}) {
  const t = useTranslations("shared.homes.device");
  const th = useTranslations("shared.homes");
  const tp = useTranslations("shared.pages");
  const theme = useTheme();
  const failure = useFailure();
  const save = useArrangeDevice(home);
  const systemName = device.own_name ?? device.name;
  // `own_room` is there when this home says the room: what its system says, or nothing.
  const systemRoom = (device.own_room ?? device.room) || null;
  const [name, setName] = useState(device.own_name ? device.name : "");
  const [room, setRoom] = useState(device.own_room == null ? "" : (device.room ?? ""));
  const [typing, setTyping] = useState(false);
  const rooms = [...new Set([...roomNames(devices), ...(room ? [room] : [])])].filter(
    (r) => r !== systemRoom,
  );
  const [shown, setShown] = useState(!device.hidden);
  return (
    <>
      <Field label={t("name")} placeholder={systemName} maxLength={80} value={name} onChangeText={setName} />
      <Note>{t("nameAbout", { name: systemName })}</Note>
      {typing ? (
        <Field label={t("room")} maxLength={80} autoFocus value={room} onChangeText={setRoom} />
      ) : (
        <Pick
          titled
          label={t("room")}
          options={[
            { value: "", label: systemRoom ?? th("noRoom") },
            ...rooms.map((r) => ({ value: r, label: r })),
          ]}
          chosen={[room]}
          onChange={([r]) => setRoom(r ?? "")}
        />
      )}
      <Note>{systemRoom ? t("roomAbout", { room: systemRoom }) : t("roomNone")}</Note>
      {!typing && (
        <Actions>
          <Button
            small
            kind="plain"
            icon="plus"
            label={t("newRoom")}
            onPress={() => {
              setRoom("");
              setTyping(true);
            }}
          />
        </Actions>
      )}
      <View style={styles.line}>
        <View style={styles.words}>
          <Text style={[styles.name, { color: theme.text }]}>{t("shown")}</Text>
          <Note>{t("shownAbout")}</Note>
        </View>
        <Toggle label={t("shown")} value={shown} onChange={setShown} />
      </View>
      {save.isError && <Notice tone="danger">{failure(save.error)}</Notice>}
      <Actions end>
        <Button kind="neutral" label={tp("cancel")} onPress={onDone} />
        <Button
          label={tp("save")}
          busy={save.isPending}
          onPress={() => {
            const [called, where] = [name.trim(), room.trim()];
            save.mutate(
              {
                device: device.id,
                name: called && called !== systemName ? called : null,
                // As its system says: it then follows what changes there.
                room: where && where !== systemRoom ? where : null,
                hidden: !shown,
              },
              { onSuccess: onDone },
            );
          }}
        />
      </Actions>
    </>
  );
}

const styles = StyleSheet.create({
  card: {
    width: "48.7%",
    flexDirection: "row",
    alignItems: "center",
    gap: 9,
    borderWidth: 1,
    borderStyle: "dashed",
    borderRadius: 14,
    padding: 10,
  },
  mark: { width: 32, height: 32, borderRadius: 16, alignItems: "center", justifyContent: "center" },
  words: { flex: 1, gap: 2 },
  name: { fontSize: 15, lineHeight: 20, fontWeight: "500" },
  line: { flexDirection: "row", alignItems: "center", gap: 12 },
});
