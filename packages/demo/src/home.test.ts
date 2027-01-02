import type { ConnectedHome, HomeDevices, HomeShares } from "@bragnan/client/home";
import { describe, expect, it } from "vitest";
import { HOUSE_DEVICES, SHOWN } from "./home";
import { DemoHomes } from "./homes";
import type { State } from "./state";

describe("the homes of the demo", () => {
  let now = 0;
  let made = 0;
  const homes = new DemoHomes(
    { uuid: () => `new-${++made}`, now: () => "2026-01-01T00:00:00Z" } as State,
    () => now,
  );
  homes.fill("mine", "Alex");
  const ask = (method: string, path = "", input = {}) =>
    homes.answer(method, new URL(`https://demo.example.test/api/v1/homes${path}`), input);
  const [house, cabin] = ask("GET") as ConnectedHome[];
  const at = `/${house!.id}`;
  const read = (...ids: string[]) =>
    (ask("GET", `${at}/devices${ids.length ? `?devices=${ids.join(",")}` : ""}`) as HomeDevices).devices;
  const press = (device: string, action: string, value?: number) =>
    ask("POST", `${at}/command`, { device, action, value });

  it("gives the devices that are asked, in their order", () => {
    expect(read("1/lock.front_door", "1/light.living_room", "1/light.gone").map((d) => d.id)).toEqual([
      "1/lock.front_door",
      "1/light.living_room",
    ]);
    expect(read().length).toBeGreaterThan(HOUSE_DEVICES.length);
    expect(read(...SHOWN)).toHaveLength(SHOWN.length);
  });

  it("does what is pressed, and what moves arrives", () => {
    press("1/cover.garage", "open");
    expect(read("1/cover.garage")[0]!.state).toBe("opening");
    now += 60_000;
    expect(read("1/cover.garage")[0]!.state).toBe("open");
    press("1/climate.house", "off");
    expect(read("1/climate.house")[0]).toMatchObject({ state: "off", can: ["temperature", "on"] });
    press("1/climate.house", "on");
    expect(read("1/climate.house")[0]!.state).toBe("heat");
  });

  it("puts the lights out with the scene of the night", () => {
    press("1/light.hallway", "on");
    press("1/scene.good_night", "run");
    expect(read("1/light.hallway", "1/light.living_room").map((d) => d.state)).toEqual(["off", "off"]);
  });

  it("keeps the names and the rooms it is given", () => {
    const device = "1/light.hallway";
    ask("PUT", `${at}/devices`, { device, name: "Entrance", room: "Downstairs", hidden: true });
    expect(read().some((d) => d.id === device)).toBe(false);
    const all = ask("GET", `${at}/devices?all=true`) as HomeDevices;
    expect(all.devices.find((d) => d.id === device)).toMatchObject({
      name: "Entrance",
      own_name: "Hallway light",
      room: "Downstairs",
      own_room: "Hallway",
      hidden: true,
    });
    ask("PUT", `${at}/devices`, { device });
    expect(read(device)[0]).toMatchObject({ name: "Hallway light", room: "Hallway", hidden: false });
  });

  it("is opened to somebody, and closed", () => {
    const { candidates, shares } = ask("GET", `${at}/shares`) as HomeShares;
    const [space] = candidates;
    const given = ask("PUT", `${at}/shares`, {
      workspace_id: space!.workspace_id,
      role: "see",
    }) as HomeShares;
    expect(given.shares).toHaveLength(shares.length + 1);
    expect(given.candidates).toEqual([]);
    ask("DELETE", `${at}/shares/${given.shares.at(-1)!.id}`);
    expect((ask("GET", `${at}/shares`) as HomeShares).shares).toHaveLength(shares.length);
  });

  it("is made, and left", () => {
    const made = ask("POST", "", { name: "The lake house" }) as ConnectedHome;
    ask("POST", `/${made.id}/hubs`, { connection_id: "other" });
    expect((ask("GET") as ConnectedHome[]).map((h) => h.hubs.length)).toEqual([2, 1, 1]);
    ask("DELETE", `/${made.id}`);
    ask("DELETE", `/${cabin!.id}/mine`);
    expect(ask("GET")).toHaveLength(1);
  });
});
