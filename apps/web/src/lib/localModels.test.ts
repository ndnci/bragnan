import { describe, expect, it } from "vitest";
import {
  blocking,
  firstView,
  LOCAL_USE_ICONS,
  LOCAL_USES,
  pollLocalModels,
  reasonKey,
  standing,
  usedPlaces,
} from "./localModels";

const machine = { cores: 8, memory_mb: 16384, gpu: null, gpu_memory_mb: 0, disk_free_mb: 1000 };
const settings = { loaded: 1, idle_minutes: 15, memory_percent: 90 };
const fits = { rating: "suited" as const, reasons: [{ code: "memory_fits", needed_mb: 1, available_mb: 2 }] };
const install = { name: "b", state: "downloading", percent: 10 };
const status = {
  machine,
  settings,
  installed: [{ name: "a", uses: ["chat" as const], size: 1, assessment: fits }],
  installing: [install],
};
const view = { installed: true, catalog: 3, status };

describe("the models of this server", () => {
  it("names every use once", () => {
    expect([...LOCAL_USES].sort()).toEqual(Object.keys(LOCAL_USE_ICONS).sort());
  });

  it("says where a model of the catalog stands", () => {
    expect(standing(status, "a").state).toBe("installed");
    expect(standing(status, "b")).toEqual({ state: "installing", install });
    expect(standing(status, "c").state).toBe("available");
  });

  it("asks again only while something moves", () => {
    expect(pollLocalModels(undefined)).toBe(false);
    expect(pollLocalModels({ ...view, installed: false, status: null })).toBe(15_000);
    expect(pollLocalModels({ ...view, status: null })).toBe(5_000);
    expect(pollLocalModels(view)).toBe(2_000);
    const failed = { ...status, installing: [{ ...install, state: "failed" }] };
    expect(pollLocalModels({ ...view, status: failed })).toBe(false);
  });

  it("opens on what is here, or on the catalog", () => {
    expect(firstView(status)).toBe("installed");
    expect(firstView({ ...status, installed: [], installing: [] })).toBe("catalog");
  });

  it("keeps the reasons that stop a download, and tells a small card from none", () => {
    const no = {
      rating: "cannot_run" as const,
      reasons: [
        { code: "gpu_needed" },
        { code: "cpu_slow" },
        { code: "disk_low", needed_mb: 9, available_mb: 1 },
      ],
    };
    expect(blocking(no).map((r) => r.code)).toEqual(["gpu_needed", "disk_low"]);
    expect(blocking(fits)).toEqual([]);
    expect(reasonKey({ code: "gpu_needed" })).toBe("gpu_none");
    expect(reasonKey({ code: "gpu_needed", needed_mb: 9, available_mb: 1 })).toBe("gpu_needed");
    expect(reasonKey({ code: "something_new" })).toBeNull();
  });

  it("lists the places a model is used", () => {
    const none = { profiles: 0, creations: 0, voices: 0, choices: 0, memory_search: false };
    expect(usedPlaces(none)).toEqual([]);
    expect(usedPlaces({ ...none, profiles: 2, choices: 1 })).toEqual([
      { place: "profiles", count: 2 },
      { place: "choices", count: 1 },
    ]);
  });
});
