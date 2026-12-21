import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import type { ScienceKit, ScienceKits } from "./api";
import { busy, cannotInstall, KIT_ICONS, ordered, workshopBlock } from "./kits";

const root = join(__dirname, "../../../..");
const catalog = JSON.parse(readFileSync(join(root, "kits/kits.json"), "utf8")) as { kits: { id: string }[] };
const en = JSON.parse(readFileSync(join(root, "packages/i18n/messages/en.json"), "utf8")) as {
  kits: { names: Record<string, string>; about: Record<string, string> };
};

function kit(id: string, over: Partial<ScienceKit> = {}): ScienceKit {
  return {
    id,
    version: "2026.12",
    channels: ["conda-forge"],
    packages: ["python=3.13"],
    platforms: ["x86_64", "aarch64"],
    download_mb: 400,
    disk_mb: 1000,
    memory_mb: 2048,
    commands: "python",
    about: "",
    licenses: ["MIT"],
    skills: ["a", "b"],
    medical: false,
    fit: "good",
    reasons: [],
    update: false,
    ...over,
  };
}

function view(kits: ScienceKit[], workshop: Partial<ScienceKits["workshop"]> = {}): ScienceKits {
  return {
    workshop: { configured: true, on: true, ready: true, memory_mb: 4096, ...workshop },
    free_bytes: 50 * 2 ** 30,
    processor: "x86_64",
    kits,
  };
}

describe("science kits", () => {
  it("have an icon, a name and a text for every kit of the catalog", () => {
    const ids = catalog.kits.map((k) => k.id);
    expect(Object.keys(KIT_ICONS)).toEqual(ids);
    expect(Object.keys(en.kits.names)).toEqual(ids);
    expect(Object.keys(en.kits.about)).toEqual(ids);
  });

  it("say what the workshop lacks first", () => {
    expect(workshopBlock(view([], { configured: false, on: false, ready: false }))).toBe("unconfigured");
    expect(workshopBlock(view([], { on: false }))).toBe("off");
    expect(workshopBlock(view([], { ready: false }))).toBe("image");
    expect(workshopBlock(view([]))).toBeNull();
  });

  it("say why a kit cannot be installed", () => {
    expect(cannotInstall(view([], { on: false }), kit("data"))).toBe("workshop.off");
    expect(cannotInstall(view([]), kit("data", { state: "installing" }))).toBe("busy");
    expect(cannotInstall(view([]), kit("cfd", { fit: "no", reasons: ["processor"] }))).toBe(
      "reasons.processor",
    );
    expect(cannotInstall(view([]), kit("data", { fit: "no", reasons: ["disk"] }))).toBe("reasons.disk");
    // Too little memory slows a kit down; it does not keep it out.
    expect(cannotInstall(view([]), kit("data", { fit: "tight", reasons: ["memory"] }))).toBeNull();
  });

  it("put what is installed first, then what is being done, keeping the catalog's order", () => {
    const list = [
      kit("data"),
      kit("maths", { state: "waiting" }),
      kit("r", { state: "ready" }),
      kit("ml"),
      kit("cad", { state: "ready" }),
    ];
    expect(ordered(list).map((k) => k.id)).toEqual(["r", "cad", "maths", "data", "ml"]);
    expect(busy(kit("x", { state: "removing" }))).toBe(true);
    expect(busy(kit("x", { state: "failed" }))).toBe(false);
  });
});
