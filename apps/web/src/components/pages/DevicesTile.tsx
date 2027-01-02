"use client";

import { ActionIcon, Button, Slider, UnstyledButton } from "@mantine/core";
import {
  IconArrowBarToDown,
  IconArrowBarToUp,
  IconBattery2,
  IconBolt,
  IconBuildingWarehouse,
  IconBulb,
  IconDeviceSpeaker,
  IconDeviceTv,
  IconDoor,
  IconDroplet,
  IconFlame,
  IconGauge,
  IconHandClick,
  IconLock,
  IconLockOpen,
  IconMinus,
  IconPlayerPause,
  IconPlayerPlay,
  IconPlayerStop,
  IconPlug,
  IconPlugConnected,
  IconPlus,
  IconPropeller,
  IconRipple,
  IconRouter,
  IconSparkles,
  IconSun,
  IconTemperature,
  IconUser,
  IconWalk,
  IconWindow,
  type Icon,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { createElement, useState, type CSSProperties } from "react";
import {
  degreesSaid,
  isActive,
  letsIn,
  MOST_DEVICES,
  pressOf,
  saidOf,
  warmer,
  type HomeAction,
  type HomeDevice,
  type HomeDeviceKind,
  type HomeSpeech,
} from "@bragnan/client/home";
import type { TileConfig } from "@bragnan/client/pages";
import { useApiConnections } from "@/lib/api";
import { useCommand, useHome } from "@/lib/home";
import { useUi } from "@/lib/store";
import { useSure } from "@/lib/useSure";
import { DisabledReason, Explained } from "../Explain";
import { Notice } from "../Notice";
import { useNotify } from "../panels/ui";
import { MultiSelect, Select } from "../Select";
import { Failed } from "./parts";
import { ApiProblem, useApiProblem } from "./Reading";
import { NotYet } from "./things";
import { TileSkeleton } from "./Waiting";

const ICONS: Record<HomeDeviceKind, Icon> = {
  light: IconBulb,
  switch: IconPlug,
  fan: IconPropeller,
  humidifier: IconDroplet,
  cover: IconWindow,
  valve: IconDroplet,
  lock: IconLock,
  climate: IconTemperature,
  media_player: IconDeviceSpeaker,
  scene: IconSparkles,
  script: IconPlayerPlay,
  button: IconHandClick,
  sensor: IconGauge,
  binary_sensor: IconRouter,
  person: IconUser,
};
/** What it measures or opens says more than its kind. */
const BY_CLASS: Record<string, Icon> = {
  garage: IconBuildingWarehouse,
  garage_door: IconBuildingWarehouse,
  door: IconDoor,
  gate: IconDoor,
  window: IconWindow,
  tv: IconDeviceTv,
  temperature: IconTemperature,
  humidity: IconDroplet,
  moisture: IconRipple,
  water: IconDroplet,
  power: IconBolt,
  energy: IconBolt,
  battery: IconBattery2,
  illuminance: IconSun,
  smoke: IconFlame,
  gas: IconFlame,
  motion: IconWalk,
  occupancy: IconUser,
  presence: IconUser,
};
/** The buttons of a device have the colour of its widget, as the device itself has when it is lit. */
const TINTED = {
  "--ai-bg": "color-mix(in srgb, var(--accent) 18%, transparent)",
  "--ai-hover": "color-mix(in srgb, var(--accent) 28%, transparent)",
  "--ai-color": "var(--accent)",
  "--slider-color": "var(--accent)",
} as CSSProperties;
/** In the order of the list they are chosen in. */
const KINDS = Object.keys(ICONS) as HomeDeviceKind[];

function iconOf(device: HomeDevice): Icon {
  if (device.kind === "lock" && isActive(device)) return IconLockOpen;
  return BY_CLASS[device.class ?? ""] ?? ICONS[device.kind];
}

/** What it says now, and degrees, in the language of the page. */
function useSaid() {
  const t = useTranslations("pages.devices");
  const format = useFormatter();
  const speech: HomeSpeech = {
    state: (word) => t(`states.${word}`),
    now: (degrees) => t("now", { degrees }),
    code: () => t("code"),
    number: (n, options) => format.number(n, options),
    date: (at) => format.dateTime(at, { dateStyle: "medium", timeStyle: "short" }),
  };
  return {
    say: (device: HomeDevice) => saidOf(device, speech),
    degrees: (n: number, unit?: string | null) => degreesSaid(n, unit, speech),
  };
}

/** The devices of the home of whoever looks at the page, as their Home Assistant says they are. */
export function DevicesTile({ config }: { config: TileConfig }) {
  const t = useTranslations("pages.devices");
  const notify = useNotify();
  const sure = useSure();
  const problemOf = useApiProblem();
  const openSettings = useUi((s) => s.openSettings);
  const connection = config.connection_id ?? "";
  const ids = config.devices ?? [];
  const connections = useApiConnections();
  const home = useHome(connection, ids);
  const command = useCommand(connection, ids);
  const named = connections.data?.find((c) => c.id === connection)?.name;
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
  const send = (device: HomeDevice, action: HomeAction, value?: number) => {
    const act = () =>
      command.mutate(
        { device: device.id, action, value },
        {
          onError: notify.error,
          onSuccess: ({ problem: why, said }) => {
            if (why) notify.warn(`${t("notDone", { name: device.name })} ${said ?? problemOf(why, named)}`);
          },
        },
      );
    const asks = letsIn(device, action);
    if (asks) void sure(asks === "unlock" ? "deviceUnlock" : "deviceOpen", { name: device.name }, act);
    else act();
  };
  const gone = ids.filter((id) => !devices.some((d) => d.id === id));
  const off = commands ? null : t("readOnly");
  return (
    <div className="flex flex-col gap-2.5">
      <ul className="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(148px,1fr))] gap-2 p-0">
        {devices.map((d) => (
          <One key={d.id} device={d} off={off} onSend={(action, value) => send(d, action, value)} />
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

function One({
  device,
  off,
  onSend,
}: {
  device: HomeDevice;
  /** Why nothing can be commanded. */
  off: string | null;
  onSend: (action: HomeAction, value?: number) => void;
}) {
  const t = useTranslations("pages.devices");
  const format = useFormatter();
  const { say, degrees } = useSaid();
  /** Where the finger is, before it is let go: one command, not one for each step. */
  const [sliding, setSliding] = useState<number | null>(null);
  const active = isActive(device);
  const press = pressOf(device);
  const has = (action: HomeAction) => device.can.includes(action);
  const big = device.kind === "sensor";
  const said = say(device);
  const head = (
    <>
      <span
        className={`grid size-8 shrink-0 place-items-center rounded-full ${
          active
            ? "bg-accent text-[var(--mantine-color-body)]"
            : press
              ? "bg-[color-mix(in_srgb,var(--accent)_18%,transparent)] text-accent"
              : "text-muted"
        }`}
      >
        {createElement(iconOf(device), { size: 18, stroke: 1.7, "aria-hidden": true })}
      </span>
      <span className="flex min-w-0 flex-col text-start">
        <span className="line-clamp-2 text-sm font-medium [overflow-wrap:anywhere]" dir="auto">
          {device.name}
        </span>
        {said && (
          <span
            className={
              big ? "truncate text-base font-semibold tabular-nums" : "line-clamp-2 text-xs text-muted"
            }
            dir="auto"
          >
            {said}
          </span>
        )}
      </span>
    </>
  );
  const level = sliding ?? device.level ?? 0;
  const slides =
    off === null &&
    has("level") &&
    (active || device.kind === "cover" || device.kind === "valve" || sliding !== null);
  const round = (action: HomeAction, icon: Icon, disabled = false) => {
    const Shown = icon;
    const label = t(`does.${action}`, { name: device.name });
    return (
      <DisabledReason key={action} reason={off} info={label}>
        <ActionIcon
          size={34}
          variant="light"
          style={TINTED}
          aria-label={label}
          disabled={off !== null || disabled}
          onClick={() => onSend(action)}
        >
          <Shown size={17} aria-hidden="true" />
        </ActionIcon>
      </DisabledReason>
    );
  };
  return (
    <li
      data-testid="home-device"
      data-device={device.id}
      className={`flex min-w-0 flex-col gap-2 rounded-xl p-2.5 ${
        active
          ? "bg-[color-mix(in_srgb,var(--accent)_14%,transparent)]"
          : "bg-[color-mix(in_srgb,var(--accent)_5%,transparent)]"
      } ${device.state === "unavailable" ? "opacity-60" : ""}`}
    >
      {press ? (
        <DisabledReason reason={off} info={t(`does.${press}`, { name: device.name })} className="flex">
          <UnstyledButton
            className="-m-1 flex w-[calc(100%+8px)] items-center gap-2.5 rounded-lg p-1 transition-colors enabled:hover:bg-[color-mix(in_srgb,var(--accent)_12%,transparent)]"
            aria-label={t(`does.${press}`, { name: device.name })}
            disabled={off !== null}
            onClick={() => onSend(press)}
          >
            {head}
          </UnstyledButton>
        </DisabledReason>
      ) : (
        <div className="flex items-center gap-2.5">{head}</div>
      )}
      {(has("open") || has("close")) && (
        <div className="flex justify-center gap-1.5">
          {has("open") && round("open", IconArrowBarToUp)}
          {has("stop") && round("stop", IconPlayerStop)}
          {has("close") && round("close", IconArrowBarToDown)}
        </div>
      )}
      {has("temperature") && (
        <div className="flex items-center justify-between gap-1.5">
          {([-1, 1] as const).map((by) => {
            const next = warmer(device, by);
            const label = t(by === 1 ? "warmer" : "colder", { name: device.name });
            const Shown = by === 1 ? IconPlus : IconMinus;
            return (
              <DisabledReason key={by} reason={off} info={label} className={by === 1 ? "order-3" : "order-1"}>
                <ActionIcon
                  size={34}
                  variant="light"
                  style={TINTED}
                  aria-label={label}
                  disabled={off !== null || next === null}
                  onClick={() => next !== null && onSend("temperature", next)}
                >
                  <Shown size={17} aria-hidden="true" />
                </ActionIcon>
              </DisabledReason>
            );
          })}
          <span className="order-2 whitespace-nowrap text-base font-semibold tabular-nums">
            {degrees(device.target ?? 0, device.unit)}
          </span>
        </div>
      )}
      {device.kind === "climate" && (has("on") || has("off")) && (
        <DisabledReason
          reason={off}
          info={t(active ? "does.off" : "does.on", { name: device.name })}
          className="inline-flex self-center"
        >
          <Button
            size="compact-xs"
            variant="subtle"
            color="var(--accent)"
            disabled={off !== null || !has(active ? "off" : "on")}
            onClick={() => onSend(active ? "off" : "on")}
          >
            {t(active ? "turnOff" : "turnOn")}
          </Button>
        </DisabledReason>
      )}
      {slides && (
        <Slider
          size="sm"
          style={TINTED}
          min={device.kind === "light" ? 1 : 0}
          max={100}
          label={(n) => format.number(n / 100, { style: "percent" })}
          thumbLabel={t("level", { name: device.name })}
          value={level}
          onChange={setSliding}
          onChangeEnd={(n) => {
            setSliding(null);
            onSend("level", n);
          }}
        />
      )}
    </li>
  );
}

/** Which Home Assistant, and which of its devices. */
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
  const { say } = useSaid();
  const openSettings = useUi((s) => s.openSettings);
  const connections = useApiConnections();
  const homes = (connections.data ?? []).filter((c) => c.setup?.service === "homeassistant");
  // The only one there is needs no choice.
  const connection = config.connection_id ?? (homes.length === 1 ? homes[0]!.id : undefined);
  const chosen = homes.find((c) => c.id === connection);
  const home = useHome(connection ?? "", null);
  const connect = {
    label: t("connect"),
    icon: <IconPlugConnected size={16} aria-hidden="true" />,
    run: () => openSettings("apis"),
  };
  if (connections.data && homes.length === 0)
    return (
      <NotYet label={t("connect")} onClick={connect.run}>
        {t("none")}
      </NotYet>
    );
  const devices = home.data?.devices ?? [];
  const known = new Set(devices.map((d) => d.id));
  const ids = config.devices ?? [];
  const data = KINDS.flatMap((kind) => {
    const items = devices
      .filter((d) => d.kind === kind)
      .map((d) => {
        const Drawn = iconOf(d);
        return {
          value: d.id,
          label: d.name,
          hint: say(d) || undefined,
          icon: <Drawn size={16} aria-hidden="true" />,
          keywords: d.id,
        };
      });
    return items.length > 0 ? [{ group: t(`kinds.${kind}`), items }] : [];
  });
  // One that is gone stays in the list, or it could not be taken away.
  const gone = ids.filter((id) => !known.has(id)).map((id) => ({ value: id, label: id }));
  return (
    <>
      {(homes.length > 1 || (config.connection_id && !chosen)) && (
        <Select
          label={t("which")}
          placeholder={t("whichChoose")}
          allowDeselect={false}
          value={chosen?.id ?? null}
          error={errors.connection_id}
          data={homes.map((c) => ({ value: c.id, label: c.name, hint: c.setup?.base_url }))}
          actions={[connect]}
          onChange={(id) => id && onChange({ connection_id: id })}
        />
      )}
      {home.data?.problem && (
        <Notice role="alert">
          <ApiProblem code={home.data.problem} api={chosen?.name} />
        </Notice>
      )}
      <MultiSelect
        data-autofocus
        label={t("devices")}
        description={t("devicesAbout")}
        placeholder={t("devicesChoose")}
        nothingFoundMessage={t("devicesNone")}
        maxValues={MOST_DEVICES}
        searching={Boolean(connection) && home.isPending}
        value={ids}
        error={errors.devices ?? errors.connection_id}
        data={[...data, ...gone]}
        onChange={(now) => onChange({ connection_id: connection, devices: now })}
      />
      {home.data && !home.data.commands && !home.data.problem && (
        <p className="m-0 text-xs text-muted">{t("readOnlyFields")}</p>
      )}
    </>
  );
}
