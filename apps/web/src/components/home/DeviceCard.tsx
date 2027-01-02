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
  pressOf,
  saidOf,
  warmer,
  type HomeAction,
  type HomeDevice,
  type HomeDeviceKind,
  type HomeSpeech,
} from "@bragnan/client/home";
import type { useCommand } from "@/lib/home";
import { useSure } from "@/lib/useSure";
import { DisabledReason } from "../Explain";
import { useApiProblem } from "../pages/Reading";
import { useNotify } from "../panels/ui";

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
export const KINDS = Object.keys(ICONS) as HomeDeviceKind[];

export function iconOf(device: HomeDevice): Icon {
  if (device.kind === "lock" && isActive(device)) return IconLockOpen;
  return BY_CLASS[device.class ?? ""] ?? ICONS[device.kind];
}

/** What it says now, and degrees, in the language of the page. */
export function useSaid() {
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

/** Asks a device for something: what lets somebody in is asked first, and what was not done is said. `named`: its system. */
export function useSend(command: ReturnType<typeof useCommand>, named?: string) {
  const t = useTranslations("pages.devices");
  const notify = useNotify();
  const sure = useSure();
  const problemOf = useApiProblem();
  return (device: HomeDevice, action: HomeAction, value?: number) => {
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
}

/** The cards of devices, as many on a line as there is room for. */
export const DEVICES = "m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(148px,1fr))] gap-2 p-0";

/** A device: what it says now, and its buttons. */
export function DeviceCard({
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
