// The fictional home of the demo (ADR-0306): what its Home Assistant would say, and what a press changes in it.

import { pressed, type HomeAction, type HomeDevice } from "@bragnan/client/home";
import type { Item } from "./contract";

/** What a shutter or a lock takes to move. */
const MOVES_MS = 2_500;

export const HOME_ASSISTANT: Item = {
  name: "Home Assistant",
  kind: "rest",
  service: "homeassistant",
  base_url: "https://home.example/api",
  key_hosts: ["home.example"],
  auth: { as: "bearer" },
  allow_changes: true,
};

const device = (id: string, name: string, state: string, more: Partial<HomeDevice> = {}): HomeDevice => ({
  id,
  kind: id.split(".")[0] as HomeDevice["kind"],
  name,
  state,
  code: false,
  can: [],
  hidden: false,
  ...more,
});

const switched: HomeAction[] = ["on", "off"];
const moved: HomeAction[] = ["open", "close", "stop"];

const GOOD_NIGHT = "scene.good_night";

export const HOUSE_DEVICES: readonly HomeDevice[] = [
  device("light.living_room", "Living room lamp", "on", {
    room: "Living room",
    level: 60,
    can: [...switched, "level"],
  }),
  device("climate.house", "Heating", "heat", {
    room: "Living room",
    current: 19.5,
    target: 20,
    least: 7,
    most: 25,
    step: 0.5,
    unit: "°C",
    can: ["temperature", "off"],
  }),
  device("lock.front_door", "Front door", "locked", { room: "Hallway", can: ["lock", "unlock"] }),
  device("cover.bedroom", "Bedroom shutter", "open", { room: "Bedroom", class: "shutter", can: moved }),
  device("cover.garage", "Garage", "closed", { room: "Garage", class: "garage", can: moved }),
  device("media_player.kitchen", "Kitchen radio", "paused", {
    room: "Kitchen",
    level: 35,
    can: ["play", "pause", "level"],
  }),
  device("sensor.garden_temperature", "Garden", "12.4", { room: "Garden", class: "temperature", unit: "°C" }),
  device(GOOD_NIGHT, "Good night", "unknown", { can: ["run"] }),
  device("light.hallway", "Hallway light", "off", { room: "Hallway", can: switched }),
  device("switch.washing_machine", "Washing machine", "off", {
    room: "Garage",
    class: "outlet",
    can: switched,
  }),
  device("binary_sensor.kitchen_window", "Kitchen window", "off", { room: "Kitchen", class: "window" }),
  device("light.bedside", "Bedside lamp", "off", { room: "Bedroom", can: [...switched, "level"] }),
  device("light.worktop", "Worktop", "on", { room: "Kitchen", level: 80, can: [...switched, "level"] }),
  device("sensor.window_battery", "Battery of the window", "81", {
    room: "Kitchen",
    class: "battery",
    unit: "%",
  }),
  device("sensor.power", "Power used now", "420", { class: "power", unit: "W" }),
];
/** Those of the page of the morning. */
export const SHOWN = HOUSE_DEVICES.slice(0, 8).map((d) => `1/${d.id}`);

/** What a neighbour's own system adds to it. */
export const SHED: readonly HomeDevice[] = [
  device("valve.garden", "Watering", "closed", { room: "Garden", can: moved.slice(0, 2) }),
  device("light.terrace", "Terrace lights", "off", { room: "Garden", can: switched }),
];

/** Another home. */
export const CABIN: readonly HomeDevice[] = [
  device("climate.stove", "Stove", "off", {
    room: "Living room",
    current: 8,
    target: 17,
    least: 7,
    most: 25,
    step: 0.5,
    unit: "°C",
    can: ["temperature", "on"],
  }),
  device("light.porch", "Porch", "off", { can: switched }),
  device("binary_sensor.door", "Front door", "off", { class: "door" }),
];

const ENDS: Record<string, string> = {
  opening: "open",
  closing: "closed",
  locking: "locked",
  unlocking: "unlocked",
};

export class DemoHome {
  private devices: HomeDevice[];
  /** When what moves has arrived. */
  private readonly until = new Map<string, number>();

  constructor(
    private readonly now: () => number,
    devices: readonly HomeDevice[],
  ) {
    this.devices = devices.map((d) => ({ ...d }));
  }

  /** How they are now. */
  read(): readonly HomeDevice[] {
    this.devices = this.devices.map((d) => {
      const end = ENDS[d.state];
      return end && (this.until.get(d.id) ?? 0) <= this.now() ? { ...d, state: end } : d;
    });
    return this.devices;
  }

  press(id: string, action: HomeAction, value?: number) {
    this.devices = this.read().map((d) => {
      // What the scene is for: the lights go out.
      if (d.kind === "light" && id === GOOD_NIGHT) return { ...d, state: "off" };
      if (d.id !== id) return d;
      this.until.set(d.id, this.now() + MOVES_MS);
      return action === "stop"
        ? { ...d, state: ENDS[d.state] ? "open" : d.state }
        : this.done(d, action, value);
    });
  }

  private done(device: HomeDevice, action: HomeAction, value?: number): HomeDevice {
    if (device.kind !== "climate" || (action !== "on" && action !== "off"))
      return pressed(device, action, value);
    const can: HomeAction[] = ["temperature", action === "off" ? "on" : "off"];
    return { ...device, state: action === "off" ? "off" : "heat", can };
  }
}
