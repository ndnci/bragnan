import { describe, expect, it } from "vitest";
import {
  isActive,
  letsIn,
  lit,
  mayIn,
  pressed,
  pressOf,
  readAgainIn,
  roomNames,
  roomsOf,
  saidOf,
  warmer,
  withPressed,
  wordOf,
  type HomeDevice,
  type HomeSpeech,
} from "./home";

const device = (more: Partial<HomeDevice>): HomeDevice => ({
  id: "light.kitchen",
  kind: "light",
  name: "Kitchen",
  state: "off",
  code: false,
  hidden: false,
  can: ["on", "off", "level"],
  ...more,
});
const home = (...devices: HomeDevice[]) => ({ devices, commands: true });

describe("the devices of a home", () => {
  it("says what a sensor with two states means by them", () => {
    const sensor = (state: string, kind: string | null) =>
      wordOf({ kind: "binary_sensor", state, class: kind });
    expect(sensor("on", "window")).toBe("open");
    expect(sensor("off", "window")).toBe("closed");
    expect(sensor("on", "battery")).toBe("low");
    expect(sensor("off", "lock")).toBe("locked");
    expect(sensor("on", null)).toBe("on");
    expect(sensor("unavailable", "window")).toBe("unavailable");
  });

  it("leaves figures and names of places as they are, and the date of a scene unsaid", () => {
    expect(wordOf({ kind: "sensor", state: "21.4", class: "temperature" })).toBeNull();
    expect(wordOf({ kind: "person", state: "Work", class: null })).toBeNull();
    expect(wordOf({ kind: "person", state: "not_home", class: null })).toBe("away");
    expect(wordOf({ kind: "scene", state: "2027-01-02T07:00:00+00:00", class: null })).toBeNull();
    expect(wordOf({ kind: "scene", state: "unknown", class: null })).toBeNull();
    expect(wordOf({ kind: "climate", state: "dry", class: null })).toBe("drying");
  });

  it("knows what one press does, and does nothing of what the device cannot", () => {
    expect(pressOf(device({}))).toBe("on");
    expect(pressOf(device({ state: "on" }))).toBe("off");
    expect(pressOf(device({ state: "unavailable", can: [] }))).toBeNull();
    expect(pressOf(device({ kind: "lock", state: "locked", can: ["lock", "unlock"] }))).toBe("unlock");
    expect(pressOf(device({ kind: "lock", state: "jammed", can: ["lock", "unlock"] }))).toBe("lock");
    expect(pressOf(device({ kind: "media_player", state: "playing", can: ["play", "pause"] }))).toBe("pause");
    expect(pressOf(device({ kind: "media_player", state: "off", can: ["on", "off"] }))).toBe("on");
    expect(pressOf(device({ kind: "cover", state: "open", can: ["open", "close"] }))).toBeNull();
    expect(pressOf(device({ kind: "sensor", state: "4", can: [] }))).toBeNull();
  });

  it("asks before what lets somebody in, and only then", () => {
    expect(letsIn({ kind: "lock", class: null }, "unlock")).toBe("unlock");
    expect(letsIn({ kind: "lock", class: null }, "lock")).toBeNull();
    expect(letsIn({ kind: "cover", class: "garage" }, "open")).toBe("open");
    expect(letsIn({ kind: "cover", class: "garage" }, "level")).toBe("open");
    expect(letsIn({ kind: "cover", class: "garage" }, "close")).toBeNull();
    expect(letsIn({ kind: "cover", class: "shutter" }, "open")).toBeNull();
  });

  it("shows a press at once, on that device only", () => {
    const now = withPressed(home(device({}), device({ id: "light.hall" })), "light.kitchen", "on");
    expect(now.devices?.map((d) => d.state)).toEqual(["on", "off"]);
    expect(pressed(device({ state: "on", level: 80 }), "level", 0)).toMatchObject({ state: "off", level: 0 });
    expect(pressed(device({ kind: "cover", state: "closed" }), "open").state).toBe("opening");
    expect(isActive(pressed(device({ kind: "lock", state: "locked" }), "unlock"))).toBe(true);
  });

  it("is read sooner while something moves, and later when it does not answer", () => {
    const calm = readAgainIn(home(device({})));
    expect(readAgainIn(home(device({ kind: "cover", state: "closing" })))).toBeLessThan(calm);
    expect(readAgainIn({ commands: false, problem: "unreachable" })).toBeGreaterThan(calm);
    expect(readAgainIn(undefined)).toBeGreaterThan(calm);
  });

  it("goes one step at a time, within what the heating accepts", () => {
    const heating = device({ kind: "climate", state: "heat", target: 20.1, least: 7, most: 20.5, step: 0.1 });
    expect(warmer(heating, 1)).toBe(20.2);
    expect(warmer({ ...heating, target: 20.5 }, 1)).toBeNull();
    expect(warmer({ ...heating, target: 7 }, -1)).toBeNull();
    expect(warmer({ ...heating, target: null }, 1)).toBeNull();
  });

  it("is said with its figure and what it is at", () => {
    const speech: HomeSpeech = {
      state: (word) => `<${word}>`,
      now: (degrees) => `now ${degrees}`,
      code: () => "a code",
      number: (n, { style }) => (style ? `${n * 100} %` : String(n)),
      date: (at) => at.toISOString(),
    };
    const say = (more: Partial<HomeDevice>) => saidOf(device(more), speech);
    expect(say({ state: "on", level: 60 })).toBe("<on> · 60 %");
    expect(say({ level: 60 })).toBe("<off>");
    expect(say({ kind: "climate", state: "heat", current: 19.5, unit: "°C" })).toBe(
      "<heat> · now 19.5\u00a0°C",
    );
    expect(say({ kind: "climate", state: "heat", current: 19.5 })).toBe("<heat> · now 19.5°");
    expect(say({ kind: "lock", state: "locked", code: true })).toBe("<locked> · a code");
    expect(say({ kind: "media_player", state: "playing", level: 30, playing: "A song" })).toBe(
      "<playing> · A song",
    );
    expect(say({ kind: "sensor", state: "21.4", unit: "%" })).toBe("21.4\u00a0%");
    expect(say({ kind: "sensor", state: "2027-01-02T07:00:00+00:00", class: "timestamp" })).toBe(
      "2027-01-02T07:00:00.000Z",
    );
    expect(say({ kind: "sensor", state: "sunny" })).toBe("sunny");
    expect(say({ kind: "scene", state: "unknown" })).toBe("");
  });
});

describe("the rooms of a home", () => {
  const all = [
    device({ id: "1/light.lamp", name: "Lamp", room: "Living room", state: "on" }),
    device({ id: "1/sensor.battery", kind: "sensor", class: "battery", name: "Battery", room: "Kitchen" }),
    device({ id: "1/sensor.air", kind: "sensor", class: "temperature", name: "Air", room: "Kitchen" }),
    device({ id: "1/light.worktop", name: "Worktop", room: "Kitchen" }),
    device({ id: "2/scene.night", kind: "scene", name: "Good night", state: "unknown" }),
    device({ id: "2/light.cafe", name: "Café", room: "Room 10" }),
    device({ id: "2/light.old", name: "Old lamp", room: "Room 2" }),
  ];
  const said = (typed: string) =>
    roomsOf(all, typed, "en").map((r) => [r.name, r.devices.map((d) => d.name), r.more.map((d) => d.name)]);

  it("come in the order of their names, what is in none last, and what is pressed before what only says", () => {
    expect(said("")).toEqual([
      ["Kitchen", ["Worktop", "Air"], ["Battery"]],
      ["Living room", ["Lamp"], []],
      ["Room 2", ["Old lamp"], []],
      ["Room 10", ["Café"], []],
      [null, ["Good night"], []],
    ]);
  });

  it("are searched by device and by room, without accents, and what is found is never put aside", () => {
    expect(said("cafe")).toEqual([["Room 10", ["Café"], []]]);
    expect(said("kitchen battery")).toEqual([["Kitchen", ["Battery"], []]]);
    expect(said("nothing")).toEqual([]);
  });

  it("are named once, and say how many lights are on", () => {
    expect(roomNames(all)).toHaveLength(4);
    expect(lit(all)).toBe(1);
  });

  it("let do what a role has, and no more", () => {
    expect(mayIn({ role: "see" }, "command")).toBe(false);
    expect(mayIn({ role: "command" }, "command")).toBe(true);
    expect(mayIn({ role: "manage" }, "own")).toBe(false);
    expect(mayIn({ role: "own" }, "manage")).toBe(true);
  });
});
