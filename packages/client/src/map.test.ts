import { describe, expect, it } from "vitest";
import { apart, framed, namesOf, placeLinks, straight, wayLinks, type MapLink } from "./map";

const castle = {
  lat: 38.71165,
  lng: -9.13344,
  label: "Castle & walls",
  address: "Rua de Santa Cruz, Lisbon",
};
const cathedral = { lat: 38.71045, lng: -9.13306, label: "Cathedral" };
const square = { lat: 38.7078, lng: -9.1366, label: "Square" };
const of = (links: MapLink[], app: string) => links.find((l) => l.app === app)?.url;

describe("a place opened in a map", () => {
  it("is looked for by its name where it has an address, by its position otherwise", () => {
    const google = new URL(of(placeLinks(castle), "google")!);
    expect(google.searchParams.get("query")).toBe("Castle & walls, Rua de Santa Cruz, Lisbon");
    expect(new URL(of(placeLinks(cathedral), "google")!).searchParams.get("query")).toBe("38.71045,-9.13306");
  });
  it("opens in Waze, Apple Maps and OpenStreetMap at its position", () => {
    const links = placeLinks(castle);
    expect(of(links, "waze")).toBe("https://waze.com/ul?ll=38.71165%2C-9.13344&navigate=yes");
    expect(new URL(of(links, "apple")!).searchParams.get("q")).toBe("Castle & walls");
    expect(of(links, "osm")).toContain("mlat=38.71165&mlon=-9.13344");
  });
});

describe("a way opened in a map", () => {
  it("keeps its stops in their order", () => {
    const google = new URL(of(wayLinks([castle, cathedral, square], "walk"), "google")!);
    expect(google.searchParams.get("origin")).toBe("38.71165,-9.13344");
    expect(google.searchParams.get("waypoints")).toBe("38.71045,-9.13306");
    expect(google.searchParams.get("destination")).toBe("38.7078,-9.1366");
    expect(google.searchParams.get("travelmode")).toBe("walking");
  });
  it("is only offered where every stop goes with it", () => {
    const apps = (n: number, way: "walk" | "transit") =>
      wayLinks(
        Array.from({ length: n }, () => castle),
        way,
      ).map((l) => l.app);
    expect(apps(1, "walk")).toEqual([]);
    expect(apps(2, "walk")).toEqual(["google", "apple", "osm"]);
    expect(apps(2, "transit")).toEqual(["google", "apple"]);
    expect(apps(3, "walk")).toEqual(["google"]);
    expect(apps(3, "transit")).toEqual([]);
    expect(apps(12, "walk")).toEqual([]);
  });
});

it("a distance is the one of the earth, leg after leg", () => {
  expect(apart({ lat: 38.7223, lng: -9.1393 }, { lat: 41.1496, lng: -8.611 })).toBeCloseTo(273.7, 0);
  expect(straight([castle, cathedral, castle])).toBeCloseTo(2 * apart(castle, cathedral), 6);
  expect(straight([castle])).toBe(0);
});

describe("the names on the drawing", () => {
  const box = framed([castle, cathedral, square], [], null);
  const texts = (unit: number) => namesOf([castle, cathedral, square], box, unit).map((n) => n?.text ?? null);
  it("become one with how many more, when they would cover each other", () => {
    expect(texts(0.2)).toEqual([`${castle.label} +2`, null, null]);
    expect(texts(0.0001)).toEqual([castle.label, cathedral.label, square.label]);
  });
  it("are written before their place at the end of the map", () => {
    const far = { lat: 38.7, lng: 60, label: "Far" };
    const names = namesOf([castle, far], framed([castle, far], [], null), 0.2);
    expect(names.map((n) => n?.before)).toEqual([false, true]);
  });
});
