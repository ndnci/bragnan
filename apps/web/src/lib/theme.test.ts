import { describe, expect, it } from "vitest";
import { theme } from "./theme";

describe("windows and drawers", () => {
  it("let two fingers zoom over them (LargeWindow is made of the parts, not of Modal)", () => {
    for (const part of ["ModalRoot", "DrawerRoot"])
      expect(theme.components?.[part]?.defaultProps, part).toMatchObject({
        removeScrollProps: { allowPinchZoom: true },
      });
  });
});
