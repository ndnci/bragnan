import { afterEach, describe, expect, it, vi } from "vitest";
import { cityOf, deviceZone, sameHours, zoneCase } from "./timeZone";

const winter = new Date("2026-12-27T12:00:00Z");

afterEach(() => vi.restoreAllMocks());

function onADeviceOf(timeZone: string | undefined) {
  const real = new Intl.DateTimeFormat().resolvedOptions();
  vi.spyOn(Intl.DateTimeFormat.prototype, "resolvedOptions").mockReturnValue({
    ...real,
    timeZone: timeZone as string,
  });
}

describe("the zone of this device", () => {
  it("is the one it says", () => {
    onADeviceOf("Europe/Paris");
    expect(deviceZone()).toBe("Europe/Paris");
  });

  it.each(["UTC", "Etc/UTC", "Etc/Unknown", "Etc/GMT+3", "GMT", undefined])(
    "is not known when it says %s",
    (zone) => {
      onADeviceOf(zone);
      expect(deviceZone()).toBeNull();
    },
  );
});

describe("the same hours", () => {
  it("are those of neighbours and of a zone with two names", () => {
    expect(sameHours("Europe/Paris", "Europe/Brussels", winter)).toBe(true);
    expect(sameHours("Asia/Kolkata", "Asia/Calcutta", winter)).toBe(true);
  });

  it("are looked at over a year: London and UTC agree only in winter", () => {
    expect(sameHours("Europe/London", "UTC", winter)).toBe(false);
    expect(sameHours("Atlantic/Reykjavik", "UTC", winter)).toBe(true);
  });

  it("are not those of a zone nobody knows", () => {
    expect(sameHours("Mars/Olympus", "Europe/Paris", winter)).toBe(false);
    expect(sameHours("Mars/Olympus", "Mars/Base", winter)).toBe(false);
  });
});

describe("what is done about it", () => {
  const paris = "Europe/Paris";

  it("takes the zone of the device when nobody chose the one of the account", () => {
    expect(zoneCase({ timezone: "UTC", guessed: true, kept: "" }, paris, winter)).toBe("adopt");
  });

  it("asks when the person's own choice shows another time", () => {
    expect(zoneCase({ timezone: "UTC", guessed: false, kept: "" }, paris, winter)).toBe("ask");
  });

  it("does not ask again about a zone the person did not want, nor about its neighbours", () => {
    const account = { timezone: "UTC", guessed: false, kept: paris };
    expect(zoneCase(account, paris, winter)).toBeNull();
    expect(zoneCase(account, "Europe/Brussels", winter)).toBeNull();
    expect(zoneCase(account, "Asia/Tokyo", winter)).toBe("ask");
  });

  it("says nothing when the clocks agree, the device is silent or the instance is older", () => {
    expect(zoneCase({ timezone: paris, kept: "" }, "Europe/Brussels", winter)).toBeNull();
    expect(zoneCase({ timezone: "UTC", kept: "" }, null, winter)).toBeNull();
    expect(zoneCase({ timezone: "UTC" }, paris, winter)).toBeNull();
  });
});

it("puts the city first", () => {
  expect(cityOf("America/Indiana/Knox")).toBe("Knox, Indiana");
  expect(cityOf("America/New_York")).toBe("New York");
  expect(cityOf("UTC")).toBe("UTC");
});
