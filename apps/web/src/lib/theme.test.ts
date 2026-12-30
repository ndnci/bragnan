import { describe, expect, it } from "vitest";
import { ACCENTS } from "@bragnan/client/accents";
import { themeOf } from "./theme";

describe("windows and drawers", () => {
  it("let two fingers zoom over them (LargeWindow is made of the parts, not of Modal)", () => {
    for (const part of ["ModalRoot", "DrawerRoot"])
      expect(
        (themeOf(ACCENTS[0]!).components as Record<string, { defaultProps?: object }>)?.[part]?.defaultProps,
        part,
      ).toMatchObject({
        removeScrollProps: { allowPinchZoom: true },
      });
  });
});
