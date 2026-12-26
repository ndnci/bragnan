import { describe, expect, it } from "vitest";
import { ideasFor, lastFailure } from "@/components/panels/automations/Ask";
import type { AutomationRun } from "./api";

const run = (status: string) => ({ id: status, status }) as AutomationRun;

describe("what is asked of an automation", () => {
  it("proposes a repair only when the last run that ended failed", () => {
    expect(lastFailure(undefined)).toBeNull();
    expect(lastFailure([run("succeeded"), run("failed")])).toBeNull();
    expect(lastFailure([run("running"), run("failed"), run("succeeded")])?.status).toBe("failed");
    // A run that was left out says nothing of whether it works.
    expect(lastFailure([run("cancelled"), run("failed")])?.status).toBe("failed");
  });

  it("proposes only what makes sense for that one", () => {
    expect(ideasFor({ action: "script", trigger: "schedule" }, true)).toEqual([
      "repair",
      "clearer",
      "calmer",
      "better",
    ]);
    expect(ideasFor({ action: "notify", trigger: "manual" }, false)).toEqual(["better"]);
  });
});
