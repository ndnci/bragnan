import type { Home } from "@bragnan/client/home";
import { describe, expect, it } from "vitest";
import { DemoHome, SHOWN } from "./home";

describe("the home of the demo", () => {
  let now = 0;
  const home = new DemoHome(() => now);
  const at = (path: string) => new URL(`https://demo.example.test/api/v1/home/one${path}`);
  const read = (...ids: string[]) =>
    (home.answer("GET", at(ids.length ? `?devices=${ids.join(",")}` : ""), {}) as Home).devices!;
  const press = (device: string, action: string, value?: number) =>
    home.answer("POST", at("/command"), { device, action, value });

  it("gives the devices that are asked, in their order", () => {
    expect(read("lock.front_door", "light.living_room", "light.gone").map((d) => d.id)).toEqual([
      "lock.front_door",
      "light.living_room",
    ]);
    expect(read().length).toBeGreaterThan(SHOWN.length);
  });

  it("does what is pressed, and what moves arrives", () => {
    press("cover.garage", "open");
    expect(read("cover.garage")[0]!.state).toBe("opening");
    now += 60_000;
    expect(read("cover.garage")[0]!.state).toBe("open");
    press("climate.house", "off");
    expect(read("climate.house")[0]).toMatchObject({ state: "off", can: ["temperature", "on"] });
    press("climate.house", "on");
    expect(read("climate.house")[0]!.state).toBe("heat");
  });

  it("puts the lights out with the scene of the night", () => {
    press("light.hallway", "on");
    press("scene.good_night", "run");
    expect(read("light.hallway", "light.living_room").map((d) => d.state)).toEqual(["off", "off"]);
  });
});
