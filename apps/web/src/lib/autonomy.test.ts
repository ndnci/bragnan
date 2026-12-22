import { describe, expect, it } from "vitest";
import { type Autonomy, type AutonomySettings, modeChanges, modeOpens } from "./autonomy";

const settings = (over: Partial<AutonomySettings> = {}): AutonomySettings => ({
  admins: "careful",
  others: "careful",
  ask_pay: true,
  ask_reveal: true,
  ask_erase: true,
  ask_outside: true,
  ask_open: true,
  ...over,
});

const now = (over: Partial<Autonomy> = {}): Autonomy => ({
  settings: settings(),
  mode: "careful",
  modes: [
    { mode: "careful", settings: settings(), learning: "mode", opens_features: false },
    {
      mode: "free_for_admins",
      settings: settings({ admins: "free" }),
      learning: "mode",
      opens_features: true,
    },
    {
      mode: "free",
      settings: settings({ admins: "free", others: "free" }),
      learning: "mode",
      opens_features: true,
    },
  ],
  learning: "mode",
  learning_changeable: true,
  features: { internet: true, browser: false, app_builds: false, workshop: false },
  ...over,
});

describe("what a mode would change", () => {
  it("is nothing for the mode in place", () => {
    expect(modeChanges(now(), "careful")).toEqual([]);
    expect(modeOpens(now(), "careful")).toEqual([]);
  });

  it("names each setting, and what would ask again", () => {
    expect(modeChanges(now({ learning: "propose" }), "free")).toEqual([
      { what: "admins", from: "careful", to: "free" },
      { what: "others", from: "careful", to: "free" },
      { what: "learning", from: "propose", to: "mode" },
    ]);
    const loose = now({ settings: settings({ admins: "free", ask_erase: false }), mode: null });
    expect(modeChanges(loose, "free_for_admins")).toEqual([{ what: "ask", id: "erase" }]);
  });

  it("leaves out what it cannot change or open", () => {
    expect(modeChanges(now({ learning_changeable: false }), "free")).toHaveLength(2);
    expect(modeOpens(now(), "free")).toEqual(["browser", "workshop"]);
    expect(modeOpens(now({ features: null }), "free")).toEqual([]);
  });
});
