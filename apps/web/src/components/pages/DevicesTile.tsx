"use client";

import { Button, UnstyledButton } from "@mantine/core";
import { IconHome, IconPlugConnected } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { MOST_DEVICES, type HomeDevice } from "@bragnan/client/home";
import type { TileConfig } from "@bragnan/client/pages";
import { useOffered } from "@/lib/access";
import { useApiConnections } from "@/lib/api";
import { useCommand, useCommandIn, useHome, useHomeDevices, useHomes } from "@/lib/home";
import { useUi } from "@/lib/store";
import { Explained } from "../Explain";
import { DeviceCard, DEVICES, iconOf, KINDS, useSaid, useSend } from "../home/DeviceCard";
import { HubProblems } from "../home/HubProblems";
import { Notice } from "../Notice";
import { MultiSelect, Select } from "../Select";
import { Failed } from "./parts";
import { ApiProblem } from "./Reading";
import { NotYet } from "./things";
import { TileSkeleton } from "./Waiting";

/** The devices of a home: one that is open to whoever looks at the page, or their own Home Assistant. */
export function DevicesTile({ config }: { config: TileConfig }) {
  return config.home_id ? (
    <OfHome home={config.home_id} ids={config.devices ?? []} />
  ) : (
    <OfConnection connection={config.connection_id ?? ""} ids={config.devices ?? []} />
  );
}

function OfHome({ home, ids }: { home: string; ids: string[] }) {
  const t = useTranslations("pages.devices");
  const homes = useHomes();
  const read = useHomeDevices(home, ids);
  const send = useSend(useCommandIn(home));
  // Somebody else sees the page, and the home is not open to them.
  if (homes.data && !homes.data.some((h) => h.id === home))
    return <p className="m-0 text-sm text-muted">{t("notOpen")}</p>;
  if (read.isError && !read.data) return <Failed error={read.error} />;
  if (!read.data) return <TileSkeleton kind="devices" />;
  const { devices, hubs } = read.data;
  const answering = new Set(hubs.filter((h) => !h.problem).map((h) => String(h.number)));
  // A system that does not answer now has not lost its devices.
  const gone = ids.filter((id) => answering.has(id.split("/")[0]!) && !devices.some((d) => d.id === id));
  return (
    <div className="flex flex-col gap-2.5">
      <HubProblems hubs={hubs} reading={read.isFetching} onAgain={() => void read.refetch()} />
      <ul className={DEVICES}>
        {devices.map((d) => (
          <DeviceCard key={d.id} device={d} off={null} onSend={(action, value) => send(d, action, value)} />
        ))}
      </ul>
      {gone.length > 0 && <Notice tone="warn">{t("goneFrom", { count: gone.length })}</Notice>}
    </div>
  );
}

/** The devices of the Home Assistant of whoever looks at the page (ADR-0306). */
function OfConnection({ connection, ids }: { connection: string; ids: string[] }) {
  const t = useTranslations("pages.devices");
  const openSettings = useUi((s) => s.openSettings);
  const connections = useApiConnections();
  const home = useHome(connection, ids);
  const command = useCommand(connection, ids);
  const named = connections.data?.find((c) => c.id === connection)?.name;
  const send = useSend(command, named);
  if (home.isError && !home.data) return <Failed error={home.error} />;
  if (!home.data) return <TileSkeleton kind="devices" />;
  const { devices, problem, commands } = home.data;
  // The connection belongs to one person: whoever else sees the page is told so, and sees nothing of that home.
  if (problem === "no_connection") return <p className="m-0 text-sm text-muted">{t("notYours")}</p>;
  if (!devices)
    return (
      <Notice tone="warn">
        <span className="flex flex-col items-start gap-1.5">
          <ApiProblem code={problem ?? ""} api={named} />
          <Explained info={t("againAbout")}>
            <Button
              size="compact-xs"
              variant="light"
              loading={home.isFetching}
              onClick={() => void home.refetch()}
            >
              {t("again")}
            </Button>
          </Explained>
        </span>
      </Notice>
    );
  const gone = ids.filter((id) => !devices.some((d) => d.id === id));
  const off = commands ? null : t("readOnly");
  return (
    <div className="flex flex-col gap-2.5">
      <ul className={DEVICES}>
        {devices.map((d) => (
          <DeviceCard key={d.id} device={d} off={off} onSend={(action, value) => send(d, action, value)} />
        ))}
      </ul>
      {!commands && devices.some((d) => d.can.length > 0) && (
        <p className="m-0 text-xs text-muted">
          {t("readOnly")}{" "}
          <UnstyledButton className="text-xs font-medium text-accent" onClick={() => openSettings("apis")}>
            {t("allow")}
          </UnstyledButton>
        </p>
      )}
      {gone.length > 0 && (
        <Notice tone="warn">
          {t("gone", { count: gone.length })} <bdi dir="ltr">{gone.join(", ")}</bdi>
        </Notice>
      )}
    </div>
  );
}

/** Where a widget takes its devices: a home, or a Home Assistant connected before there were homes. */
const ofConnection = (id: string) => `connection:${id}`;

/** Which home, and which of its devices. */
export function DevicesFields({
  config,
  errors,
  onChange,
}: {
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.devices");
  const go = useUi((s) => s.go);
  const offered = useOffered("home");
  const homes = useHomes().data;
  const connections = useApiConnections().data;
  const systems = (connections ?? []).filter((c) => c.setup?.service === "homeassistant");
  const open = homes ?? [];
  const inHomes = new Set(open.flatMap((h) => h.hubs.map((hub) => hub.connection_id)));
  // One that is in a home is chosen there, unless this widget has it already.
  const apart = systems.filter((c) => !inHomes.has(c.id) || c.id === config.connection_id);
  const places = [...open.map((h) => h.id), ...apart.map((c) => ofConnection(c.id))];
  const said = config.home_id ?? (config.connection_id ? ofConnection(config.connection_id) : undefined);
  // The first one until another is chosen, as on the screen Home.
  const place = said ?? (homes && connections ? places[0] : undefined);
  const connect = {
    label: t("connect"),
    icon: <IconPlugConnected size={16} aria-hidden="true" />,
    run: () => go(offered ? { panel: "home" } : { panel: "account", section: "apis" }),
  };
  if (homes && connections && places.length === 0)
    return (
      <NotYet label={t("connect")} onClick={connect.run}>
        {t("none")}
      </NotYet>
    );
  return (
    <>
      {(places.length > 1 || (said && !places.includes(said))) && (
        <Select
          label={t("which")}
          placeholder={t("whichChoose")}
          allowDeselect={false}
          value={place ?? null}
          error={errors.home_id ?? errors.connection_id}
          data={[
            ...open.map((h) => ({
              value: h.id,
              label: h.name,
              hint: h.owner ?? undefined,
              icon: <IconHome size={16} aria-hidden="true" />,
            })),
            ...apart.map((c) => ({
              value: ofConnection(c.id),
              label: c.name,
              hint: c.setup?.base_url,
              icon: <IconPlugConnected size={16} aria-hidden="true" />,
            })),
          ]}
          actions={[connect]}
          onChange={(id) =>
            id &&
            onChange(
              open.some((h) => h.id === id)
                ? { home_id: id }
                : { connection_id: id.slice(ofConnection("").length) },
            )
          }
        />
      )}
      {place && places.includes(place) && open.some((h) => h.id === place) ? (
        <FromHome home={place} config={config} errors={errors} onChange={onChange} />
      ) : (
        <FromConnection
          connection={place?.slice(ofConnection("").length)}
          name={apart.find((c) => ofConnection(c.id) === place)?.name}
          config={config}
          errors={errors}
          onChange={onChange}
        />
      )}
    </>
  );
}

type Fields = Parameters<typeof DevicesFields>[0];

function FromHome({ home, config, errors, onChange }: Fields & { home: string }) {
  const read = useHomeDevices(home, null);
  return (
    <>
      <HubProblems
        hubs={read.data?.hubs ?? []}
        reading={read.isFetching}
        onAgain={() => void read.refetch()}
      />
      <Choose
        devices={read.data?.devices}
        pending={read.isPending}
        ids={config.devices ?? []}
        error={errors.devices}
        onChange={(devices) => onChange({ home_id: home, devices })}
      />
    </>
  );
}

function FromConnection({
  connection,
  name,
  config,
  errors,
  onChange,
}: Fields & { connection: string | undefined; name: string | undefined }) {
  const t = useTranslations("pages.devices");
  const home = useHome(connection ?? "", null);
  return (
    <>
      {home.data?.problem && (
        <Notice role="alert">
          <ApiProblem code={home.data.problem} api={name} />
        </Notice>
      )}
      <Choose
        devices={home.data?.devices ?? undefined}
        pending={Boolean(connection) && home.isPending}
        ids={config.devices ?? []}
        error={errors.devices ?? errors.connection_id}
        onChange={(devices) => onChange({ connection_id: connection, devices })}
      />
      {home.data && !home.data.commands && !home.data.problem && (
        <p className="m-0 text-xs text-muted">{t("readOnlyFields")}</p>
      )}
    </>
  );
}

function Choose({
  devices = [],
  pending,
  ids,
  error,
  onChange,
}: {
  devices: readonly HomeDevice[] | undefined;
  pending: boolean;
  ids: string[];
  error: string | undefined;
  onChange: (ids: string[]) => void;
}) {
  const t = useTranslations("pages.devices");
  const { say } = useSaid();
  const known = new Set(devices.map((d) => d.id));
  const data = KINDS.flatMap((kind) => {
    const items = devices
      .filter((d) => d.kind === kind)
      .map((d) => {
        const Drawn = iconOf(d);
        return {
          value: d.id,
          label: d.name,
          hint: [d.room, say(d)].filter(Boolean).join(" · ") || undefined,
          icon: <Drawn size={16} aria-hidden="true" />,
          keywords: d.id,
        };
      });
    return items.length > 0 ? [{ group: t(`kinds.${kind}`), items }] : [];
  });
  // One that is gone stays in the list, or it could not be taken away.
  const gone = ids.filter((id) => !known.has(id)).map((id) => ({ value: id, label: id }));
  return (
    <MultiSelect
      data-autofocus
      label={t("devices")}
      description={t("devicesAbout")}
      placeholder={t("devicesChoose")}
      nothingFoundMessage={t("devicesNone")}
      maxValues={MOST_DEVICES}
      searching={pending}
      value={ids}
      error={error}
      data={[...data, ...gone]}
      onChange={onChange}
    />
  );
}
