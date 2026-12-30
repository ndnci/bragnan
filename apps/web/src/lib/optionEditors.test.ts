import { describe, expect, it } from "vitest";
import { OPTION_EDITORS } from "./optionEditors";

describe("settings of the instance that people also choose for themselves", () => {
  it("are chosen for everyone with the same component, not in a plain list", () => {
    expect(OPTION_EDITORS.home_layout).toBeDefined();
    expect(OPTION_EDITORS.instance_accent).toBeDefined();
  });
});
