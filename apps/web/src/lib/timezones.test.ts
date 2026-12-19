// Sample text in another language, on purpose. cspell:ignore centrale
import { describe, expect, it } from "vitest";
import { filterOptions } from "./options";
import { cityOf, offsetOf, timeZoneOptions, timeZones } from "./timezones";

const winter = new Date("2026-01-15T12:00:00Z");
const summer = new Date("2026-07-15T12:00:00Z");

describe("time zones", () => {
  it("say the offset of the day", () => {
    expect(offsetOf("Europe/Paris", winter)).toBe("UTC+01:00");
    expect(offsetOf("Europe/Paris", summer)).toBe("UTC+02:00");
    expect(offsetOf("Asia/Kolkata", winter)).toBe("UTC+05:30");
    expect(offsetOf("UTC", winter)).toBe("UTC+00:00");
    expect(offsetOf("Mars/Olympus", winter)).toBe("");
  });

  it("put the city first", () => {
    expect(cityOf("America/New_York")).toBe("New York");
    expect(cityOf("America/Indiana/Knox")).toBe("Knox, Indiana");
    expect(cityOf("UTC")).toBe("UTC");
  });

  it("keep the zone in use, even one the browser does not list", () => {
    expect(timeZones("Mars/Olympus")).toContain("Mars/Olympus");
    const all = timeZones("UTC");
    expect(all.length).toBe(new Set(all).size);
    expect(all.length).toBeGreaterThan(300);
  });

  it("are found by city, region, offset or name", () => {
    const options = timeZoneOptions("UTC", "fr", winter);
    const found = (search: string) => filterOptions(options, search).map((o) => "value" in o && o.value);
    expect(found("new york")).toEqual(["America/New_York"]);
    expect(found("europe par")).toContain("Europe/Paris");
    expect(found("+05:30").length).toBeGreaterThan(0);
    expect(found("europe centrale")).toContain("Europe/Paris");
  });
});
