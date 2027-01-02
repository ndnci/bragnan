/** The lights, the shutters and the heating of a home (ADR-0306, ADR-0309): the same as on the web. */
import { Linking, StyleSheet, View } from "react-native";
import { useRouter } from "expo-router";
import { useTranslations } from "use-intl";
import { MOST_DEVICES, type HomeDevice } from "@bragnan/client/home";
import type { TileConfig } from "@bragnan/client/pages";
import { useCommand, useCommandIn, useHome, useHomeDevices, useHomes } from "@/home";
import { useApp } from "@/state";
import { CARDS, DeviceCard, KINDS, useSaid, useSend } from "../home/DeviceCard";
import { HubProblems } from "../home/HubProblems";
import { Actions, Button, Label, Note, Notice } from "../kit";
import { Pick } from "../Pick";
import { useApiProblem, useConnections } from "./ApiFields";
import type { Part } from "./fields";
import { Failed } from "./parts";
import { TileSkeleton } from "./Waiting";

/** Where an API is connected, and allowed to change things: on the web. */
function useApisOnTheWeb() {
  const { session } = useApp();
  const site = session?.instance.url.replace(/\/$/, "");
  return () => void Linking.openURL(`${site}/account/apis`).catch(() => undefined);
}

/** The devices of a home: one that is open to whoever looks at the page, or their own Home Assistant. */
export function DevicesTile({ config, tone }: { config: TileConfig; tone: string }) {
  const ids = config.devices ?? [];
  return config.home_id ? (
    <OfHome home={config.home_id} ids={ids} tone={tone} />
  ) : (
    <OfConnection connection={config.connection_id ?? ""} ids={ids} tone={tone} />
  );
}

function OfHome({ home, ids, tone }: { home: string; ids: string[]; tone: string }) {
  const t = useTranslations("shared.pages.devices");
  const homes = useHomes();
  const read = useHomeDevices(home, ids);
  const send = useSend(useCommandIn(home));
  // Somebody else sees the page, and the home is not open to them.
  if (homes.data && !homes.data.some((h) => h.id === home)) return <Note>{t("notOpen")}</Note>;
  if (read.isError && !read.data) return <Failed error={read.error} />;
  if (!read.data) return <TileSkeleton kind="devices" />;
  const { devices, hubs } = read.data;
  const answering = new Set(hubs.filter((h) => !h.problem).map((h) => String(h.number)));
  // A system that does not answer now has not lost its devices.
  const gone = ids.filter((id) => answering.has(id.split("/")[0]!) && !devices.some((d) => d.id === id));
  return (
    <View style={styles.all}>
      <HubProblems hubs={hubs} reading={read.isFetching} onAgain={() => void read.refetch()} />
      <View style={CARDS}>
        {devices.map((d) => (
          <DeviceCard
            key={d.id}
            device={d}
            tone={tone}
            off={false}
            onSend={(action, value) => send(d, action, value)}
          />
        ))}
      </View>
      {gone.length > 0 && <Notice>{t("goneFrom", { count: gone.length })}</Notice>}
    </View>
  );
}

function OfConnection({ connection, ids, tone }: { connection: string; ids: string[]; tone: string }) {
  const t = useTranslations("shared.pages.devices");
  const problemOf = useApiProblem();
  const onTheWeb = useApisOnTheWeb();
  const named = useConnections().data?.find((c) => c.id === connection)?.name;
  const home = useHome(connection, ids);
  const send = useSend(useCommand(connection, ids), named);
  if (home.isError && !home.data) return <Failed error={home.error} />;
  if (!home.data) return <TileSkeleton kind="devices" />;
  const { devices, problem, commands } = home.data;
  // The connection belongs to one person: whoever else sees the page is told so, and sees nothing of that home.
  if (problem === "no_connection") return <Note>{t("notYours")}</Note>;
  if (!devices)
    return (
      <View style={styles.all}>
        <Notice>{problemOf(problem ?? "", named)}</Notice>
        <Actions>
          <Button
            small
            kind="light"
            label={t("again")}
            busy={home.isFetching}
            onPress={() => void home.refetch()}
          />
        </Actions>
      </View>
    );
  const gone = ids.filter((id) => !devices.some((d) => d.id === id));
  return (
    <View style={styles.all}>
      <View style={CARDS}>
        {devices.map((d) => (
          <DeviceCard
            key={d.id}
            device={d}
            tone={tone}
            off={!commands}
            onSend={(action, value) => send(d, action, value)}
          />
        ))}
      </View>
      {!commands && devices.some((d) => d.can.length > 0) && (
        <>
          <Note>{t("readOnly")}</Note>
          <Actions>
            <Button small kind="plain" label={t("allow")} onPress={onTheWeb} />
          </Actions>
        </>
      )}
      {gone.length > 0 && <Notice>{`${t("gone", { count: gone.length })} ${gone.join(", ")}`}</Notice>}
    </View>
  );
}

/** Where a widget takes its devices: a home, or a Home Assistant connected before there were homes. */
const ofConnection = (id: string) => `connection:${id}`;

/** Which home, and which of its devices. */
export function DevicesFields({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.devices");
  const router = useRouter();
  const homes = useHomes();
  const connections = useConnections();
  const open = homes.data ?? [];
  const inHomes = new Set(open.flatMap((h) => h.hubs.map((hub) => hub.connection_id)));
  // One that is in a home is chosen there, unless this widget has it already.
  const apart = (connections.data ?? [])
    .filter((c) => c.setup?.service === "homeassistant")
    .filter((c) => !inHomes.has(c.id) || c.id === config.connection_id);
  const places = [
    ...open.map((h) => ({ value: h.id, label: h.name, note: h.owner ?? undefined })),
    ...apart.map((c) => ({ value: ofConnection(c.id), label: c.name, note: c.setup?.base_url })),
  ];
  const said = config.home_id ?? (config.connection_id ? ofConnection(config.connection_id) : undefined);
  // The first one until another is chosen, as on the screen Home.
  const place = said ?? ((homes.data ?? homes.error) && connections.data ? places[0]?.value : undefined);
  const home = open.find((h) => h.id === place);
  const connection = apart.find((c) => ofConnection(c.id) === place);
  // An older server has no homes.
  if ((homes.data ?? homes.error) && connections.data && places.length === 0)
    return (
      <View style={styles.field}>
        <Note>{t("none")}</Note>
        <Actions>
          <Button small kind="light" label={t("connect")} onPress={() => router.push("/home")} />
        </Actions>
      </View>
    );
  return (
    <>
      {(places.length > 1 || (said && !home && !connection)) && (
        <View style={styles.field}>
          <Label>{t("which")}</Label>
          <Pick
            label={t("which")}
            options={places}
            chosen={place ? [place] : []}
            onChange={([id]) =>
              id &&
              onChange(
                open.some((h) => h.id === id)
                  ? { home_id: id }
                  : { connection_id: id.slice(ofConnection("").length) },
              )
            }
          />
        </View>
      )}
      {home ? (
        <FromHome home={home.id} config={config} onChange={onChange} />
      ) : (
        <FromConnection
          connection={connection?.id}
          name={connection?.name}
          config={config}
          onChange={onChange}
        />
      )}
    </>
  );
}

function FromHome({ home, config, onChange }: Part & { home: string }) {
  const read = useHomeDevices(home, null);
  return (
    <>
      <HubProblems
        hubs={read.data?.hubs ?? []}
        reading={read.isFetching}
        onAgain={() => void read.refetch()}
      />
      {read.isError && <Failed error={read.error} />}
      <Choose
        devices={read.data?.devices ?? []}
        pending={read.isPending}
        ids={config.devices ?? []}
        onChange={(devices) => onChange({ home_id: home, devices })}
      />
    </>
  );
}

function FromConnection({
  connection,
  name,
  config,
  onChange,
}: Part & { connection: string | undefined; name: string | undefined }) {
  const t = useTranslations("shared.pages.devices");
  const problemOf = useApiProblem();
  const home = useHome(connection ?? "", null);
  return (
    <>
      {home.data?.problem && <Notice>{problemOf(home.data.problem, name)}</Notice>}
      {home.isError && <Failed error={home.error} />}
      <Choose
        devices={home.data?.devices ?? []}
        pending={Boolean(connection) && home.isPending}
        ids={config.devices ?? []}
        onChange={(devices) => onChange({ connection_id: connection, devices })}
      />
      {home.data && !home.data.commands && !home.data.problem && <Note>{t("readOnlyFields")}</Note>}
    </>
  );
}

function Choose({
  devices,
  pending,
  ids,
  onChange,
}: {
  devices: readonly HomeDevice[];
  pending: boolean;
  ids: string[];
  onChange: (ids: string[]) => void;
}) {
  const t = useTranslations("shared.pages.devices");
  const { say } = useSaid();
  const known = new Set(devices.map((d) => d.id));
  const options = [
    ...KINDS.flatMap((kind) => devices.filter((d) => d.kind === kind)).map((d) => ({
      value: d.id,
      label: d.name,
      note: [d.room ?? t(`kinds.${d.kind}`), say(d)].filter(Boolean).join(" · "),
      disabled: ids.length >= MOST_DEVICES && !ids.includes(d.id),
    })),
    // One that is gone stays in the list, or it could not be taken away.
    ...ids.filter((id) => !known.has(id)).map((id) => ({ value: id, label: id })),
  ];
  return (
    <View style={styles.field}>
      <Label>{t("devices")}</Label>
      <Note>{t("devicesAbout")}</Note>
      {pending ? (
        <TileSkeleton kind="devices" />
      ) : (
        <Pick many label={t("devicesChoose")} options={options} chosen={ids} onChange={onChange} />
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  all: { gap: 10 },
  field: { gap: 6 },
});
