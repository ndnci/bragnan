/** The homes of the person (ADR-0309), one at a time: its rooms with their devices, as on the web. */
import { useState } from "react";
import { Linking, StyleSheet, View } from "react-native";
import { Stack, useLocalSearchParams, useRouter } from "expo-router";
import { useLocale, useTranslations } from "use-intl";
import {
  isHomeSystem,
  lit,
  mayIn,
  roomsOf,
  type ConnectedHome,
  type HomeDevice,
  type HomeRoom,
} from "@bragnan/client/home";
import { useSeen } from "@/board";
import { useAddHub, useCommandIn, useCreateHome, useHomeDevices, useHomes } from "@/home";
import { useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { ArrangeCard, ArrangeDevice } from "@/ui/home/Arrange";
import { CARDS, DeviceCard, useSend } from "@/ui/home/DeviceCard";
import { HomePeople, HomeSystems, NewHome, ThisHome } from "@/ui/home/HomeSettings";
import { HubProblems } from "@/ui/home/HubProblems";
import { Icon } from "@/ui/icons";
import { Actions, Button, Field, Note, Notice, Screen } from "@/ui/kit";
import { FromMenu, ListMenu, useWayBack } from "@/ui/ListMenu";
import { useConnections } from "@/ui/pages/ApiFields";
import { Pick } from "@/ui/Pick";
import { SkeletonRows } from "@/ui/Skeleton";
import { useTheme } from "@/ui/theme";
import { Text } from "@/ui/Text";

export default function Homes() {
  const { id } = useLocalSearchParams<{ id?: string }>();
  const t = useTranslations("shared.homes");
  const failure = useFailure();
  const homes = useHomes();
  const home = homes.data?.find((h) => h.id === id) ?? homes.data?.[0];
  if (home) return <OneHome key={home.id} home={home} homes={homes.data!} gone={!!id && id !== home.id} />;
  return (
    <Screen>
      <Stack.Screen options={{ title: t("title") }} />
      {homes.isError && <Notice tone="danger">{failure(homes.error)}</Notice>}
      {homes.isPending && <SkeletonRows />}
      {homes.data && <NoHome />}
    </Screen>
  );
}

/** Where a system is connected, with its address and its key: on the web. */
function useConnect() {
  const { session } = useApp();
  const site = session?.instance.url.replace(/\/$/, "");
  return () => void Linking.openURL(`${site}/home`).catch(() => undefined);
}

function NoHome() {
  const t = useTranslations("shared.homes");
  const theme = useTheme();
  const connect = useConnect();
  const ready = useConnections().data?.find((c) => isHomeSystem(c.setup?.service));
  const [making, setMaking] = useState(false);
  useWayBack(making ? () => setMaking(false) : null);
  if (making) return <NewHome onDone={() => setMaking(false)} />;
  return (
    <View style={styles.none}>
      <Icon name="home" color={theme.accent} size={40} />
      <Text style={[styles.title, { color: theme.text }]}>{t("empty.title")}</Text>
      <Note>{t("empty.body")}</Note>
      {ready ? (
        <ConnectFirst connection={ready.id} name={ready.name} />
      ) : (
        <>
          <Button label={t("empty.connect")} onPress={connect} />
          <Note>{t("onTheWeb")}</Note>
        </>
      )}
      <Note>{t("empty.others")}</Note>
      <Button kind="plain" label={t("another")} onPress={() => setMaking(true)} />
    </View>
  );
}

/** Their system is connected already: one press makes the home with it. */
function ConnectFirst({ connection, name }: { connection: string; name: string }) {
  const t = useTranslations("shared.homes");
  const failure = useFailure();
  const create = useCreateHome();
  const [made, setMade] = useState<string>();
  const add = useAddHub(made ?? "");
  const failed = create.error ?? add.error;
  return (
    <>
      {failed && <Notice tone="danger">{failure(failed)}</Notice>}
      <Button
        label={t("connect.system", { name })}
        busy={create.isPending || add.isPending}
        onPress={() =>
          made ? add.mutate(connection) : create.mutate(t("first"), { onSuccess: (home) => setMade(home.id) })
        }
      />
    </>
  );
}

/** What is open over the rooms. */
type View_ = "menu" | "systems" | "people" | "home" | "new";

function OneHome({ home, homes, gone }: { home: ConnectedHome; homes: ConnectedHome[]; gone: boolean }) {
  const t = useTranslations("shared.homes");
  const router = useRouter();
  const connect = useConnect();
  useSeen("home", home.id);
  const [view, setView] = useState<View_ | null>(null);
  const [arranging, setArranging] = useState(false);
  const [arranged, setArranged] = useState<{ device: HomeDevice; devices: HomeDevice[] } | null>(null);
  const manages = mayIn(home, "manage");
  const back = arranged
    ? () => setArranged(null)
    : view === null || view === "menu" || view === "new" || !manages
      ? view && (() => setView(null))
      : () => setView("menu");
  useWayBack(back);
  const title = <Stack.Screen options={{ title: home.name }} />;
  if (arranged)
    return (
      <Screen>
        {title}
        <ArrangeDevice home={home.id} {...arranged} onDone={() => setArranged(null)} />
      </Screen>
    );
  if (view === "new")
    return (
      <Screen>
        {title}
        <NewHome
          onDone={(id) => {
            setView(null);
            if (id) router.setParams({ id });
          }}
        />
      </Screen>
    );
  if (view === "menu" && manages)
    return (
      <Screen>
        {title}
        <ListMenu
          label={t("settings.open")}
          pages={[
            { id: "systems", label: t("settings.systems"), icon: "router" },
            { id: "people", label: t("settings.people"), icon: "people" },
            { id: "home", label: t("settings.home"), icon: "home" },
          ]}
          onOpen={setView}
        />
      </Screen>
    );
  if (view) {
    const shown = view === "systems" || view === "people" ? view : "home";
    return (
      <Screen>
        {title}
        {manages && (
          <FromMenu label={t("settings.open")} name={t(`settings.${shown}`)} onBack={() => setView("menu")} />
        )}
        {shown === "systems" ? (
          <HomeSystems home={home} onConnect={connect} />
        ) : shown === "people" ? (
          <HomePeople home={home} />
        ) : (
          <ThisHome home={home} onGone={() => router.setParams({ id: "" })} />
        )}
      </Screen>
    );
  }
  return (
    <Screen>
      {title}
      {gone && <Notice>{t("notOpen")}</Notice>}
      <Pick
        label={t("which")}
        options={homes.map((h) => ({
          value: h.id,
          label: h.name,
          note: h.owner ? t("of", { name: h.owner }) : undefined,
        }))}
        chosen={[home.id]}
        onChange={([id]) => id && router.setParams({ id })}
      />
      <Actions>
        {manages && home.hubs.length > 0 && (
          <Button
            small
            kind={arranging ? "light" : "neutral"}
            icon={arranging ? "check" : "pencil"}
            label={t(arranging ? "arranged" : "arrange")}
            onPress={() => setArranging(!arranging)}
          />
        )}
        <Button
          small
          kind="neutral"
          icon="settings"
          label={t("settings.open")}
          onPress={() => setView("menu")}
        />
        <Button small kind="neutral" icon="plus" label={t("another")} onPress={() => setView("new")} />
      </Actions>
      {home.hubs.length === 0 ? (
        <>
          <Note>{t(manages ? "noSystem" : "noSystemSeen")}</Note>
          {manages && <HomeSystems home={home} onConnect={connect} />}
        </>
      ) : (
        <Rooms home={home} arranging={arranging} onArrange={setArranged} />
      )}
    </Screen>
  );
}

function Rooms({
  home,
  arranging,
  onArrange,
}: {
  home: ConnectedHome;
  arranging: boolean;
  onArrange: (one: { device: HomeDevice; devices: HomeDevice[] }) => void;
}) {
  const t = useTranslations("shared.homes");
  const theme = useTheme();
  const locale = useLocale();
  const failure = useFailure();
  const read = useHomeDevices(home.id, null, arranging);
  const send = useSend(useCommandIn(home.id));
  const [typed, setTyped] = useState("");
  if (!read.data)
    return read.isError ? <Notice tone="danger">{failure(read.error)}</Notice> : <SkeletonRows />;
  const { devices, hubs } = read.data;
  const rooms = roomsOf(devices, typed, locale);
  const draw = (d: HomeDevice) =>
    arranging ? (
      <ArrangeCard key={d.id} device={d} onOpen={() => onArrange({ device: d, devices })} />
    ) : (
      <DeviceCard
        key={d.id}
        device={d}
        tone={theme.accent}
        off={false}
        raised
        onSend={(action, value) => send(d, action, value)}
      />
    );
  return (
    <>
      <HubProblems hubs={hubs} reading={read.isFetching} onAgain={() => void read.refetch()} />
      {arranging && <Note>{t("arranging")}</Note>}
      {devices.length > 0 && <Field label={t("search")} value={typed} onChangeText={setTyped} />}
      {rooms.map((room) => (
        <Room key={room.name ?? ""} room={room} alone={rooms.length === 1 && !room.name} draw={draw} />
      ))}
      {rooms.length === 0 && hubs.some((h) => !h.problem) && (
        <Note>{t(devices.length > 0 ? "noMatch" : "noDevice")}</Note>
      )}
      {!mayIn(home, "command") && devices.length > 0 && <Note>{t("onlySee")}</Note>}
    </>
  );
}

function Room({
  room,
  alone,
  draw,
}: {
  room: HomeRoom;
  /** The only one, and it has no name: the devices need no title. */
  alone: boolean;
  draw: (device: HomeDevice) => React.ReactNode;
}) {
  const t = useTranslations("shared.homes");
  const theme = useTheme();
  const [open, setOpen] = useState(false);
  const on = lit(room.devices);
  return (
    <View style={styles.room}>
      {!alone && (
        <View style={styles.head}>
          <Text accessibilityRole="header" style={[styles.title, { color: theme.text }]}>
            {room.name ?? t("noRoom")}
          </Text>
          {on > 0 && <Note>{t("lit", { count: on })}</Note>}
        </View>
      )}
      {room.devices.length > 0 && <View style={CARDS}>{room.devices.map(draw)}</View>}
      {room.more.length > 0 && (
        <>
          <Actions>
            <Button
              small
              kind="plain"
              icon={open ? "up" : "down"}
              label={t("moreSensors", { count: room.more.length })}
              onPress={() => setOpen(!open)}
            />
          </Actions>
          {open && <View style={CARDS}>{room.more.map(draw)}</View>}
        </>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  none: { alignItems: "center", gap: 12, paddingVertical: 24 },
  title: { fontSize: 17, lineHeight: 23, fontWeight: "600" },
  room: { gap: 8 },
  head: { flexDirection: "row", alignItems: "baseline", gap: 8 },
});
