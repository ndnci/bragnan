// The fictional home of the demo (ADR-0306): what its Home Assistant would say, and what a press changes in it.

import { pressed, type HomeAction, type HomeDevice } from "@bragnan/client/home";
import type { Item } from "./contract";

const PATH = /^\/api\/v1\/home\/[^/]+(\/command)?$/;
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
  ...more,
});

const switched: HomeAction[] = ["on", "off"];
const moved: HomeAction[] = ["open", "close", "stop"];

const GOOD_NIGHT = "scene.good_night";

const DEVICES: readonly HomeDevice[] = [
  device("light.living_room", "Living room lamp", "on", { level: 60, can: [...switched, "level"] }),
  device("climate.house", "Heating", "heat", {
    current: 19.5,
    target: 20,
    least: 7,
    most: 25,
    step: 0.5,
    unit: "°C",
    can: ["temperature", "off"],
  }),
  device("lock.front_door", "Front door", "locked", { can: ["lock", "unlock"] }),
  device("cover.bedroom", "Bedroom shutter", "open", { class: "shutter", can: moved }),
  device("cover.garage", "Garage", "closed", { class: "garage", can: moved }),
  device("media_player.kitchen", "Kitchen radio", "paused", { level: 35, can: ["play", "pause", "level"] }),
  device("sensor.garden_temperature", "Garden", "12.4", { class: "temperature", unit: "°C" }),
  device(GOOD_NIGHT, "Good night", "unknown", { can: ["run"] }),
  device("light.hallway", "Hallway light", "off", { can: switched }),
  device("switch.washing_machine", "Washing machine", "off", { class: "outlet", can: switched }),
  device("binary_sensor.kitchen_window", "Kitchen window", "off", { class: "window" }),
  device("sensor.power", "Power used now", "420", { class: "power", unit: "W" }),
];
/** Those of the page of the morning. */
export const SHOWN = DEVICES.slice(0, 8).map((d) => d.id);

const ENDS: Record<string, string> = {
  opening: "open",
  closing: "closed",
  locking: "locked",
  unlocking: "unlocked",
};

export class DemoHome {
  private devices = DEVICES.map((d) => ({ ...d }));
  /** When what moves has arrived. */
  private readonly until = new Map<string, number>();

  constructor(private readonly now: () => number) {}

  private settle() {
    this.devices = this.devices.map((d) => {
      const end = ENDS[d.state];
      return end && (this.until.get(d.id) ?? 0) <= this.now() ? { ...d, state: end } : d;
    });
  }

  /** Answers a request about it; `undefined` when it is about something else. */
  answer(method: string, url: URL, input: Item): unknown {
    const [there, command] = PATH.exec(url.pathname) ?? [];
    if (!there) return undefined;
    this.settle();
    if (!command) {
      const ids = url.searchParams.get("devices")?.split(",");
      const devices = ids ? ids.flatMap((id) => this.devices.find((d) => d.id === id) ?? []) : this.devices;
      return { devices, commands: true, problem: null };
    }
    if (method !== "POST") return undefined;
    const action = input.action as HomeAction;
    const value = typeof input.value === "number" ? input.value : undefined;
    this.devices = this.devices.map((d) => {
      // What the scene is for: the lights go out.
      if (d.kind === "light" && input.device === GOOD_NIGHT) return { ...d, state: "off" };
      if (d.id !== input.device) return d;
      this.until.set(d.id, this.now() + MOVES_MS);
      return action === "stop"
        ? { ...d, state: ENDS[d.state] ? "open" : d.state }
        : this.done(d, action, value);
    });
    return { problem: null, said: null };
  }

  private done(device: HomeDevice, action: HomeAction, value?: number): HomeDevice {
    if (device.kind !== "climate" || (action !== "on" && action !== "off"))
      return pressed(device, action, value);
    const can: HomeAction[] = ["temperature", action === "off" ? "on" : "off"];
    return { ...device, state: action === "off" ? "off" : "heat", can };
  }
}
