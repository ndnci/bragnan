import { expect, it } from "vitest";
import { screensOf } from "./screens";

const step = (id: string, tool: string, kind = "mcp_screen", status = "succeeded") => ({
  id: `step-${id}`,
  tool,
  title: tool,
  status,
  subject: { kind, id },
});

it("keeps the last screen of each service apart from those before it", () => {
  const steps = [
    step("a", "mcp_shop_change_item"),
    step("b", "mcp_maps_find"),
    step("c", "create_task", "task"),
    step("d", "mcp_shop_change_price"),
    step("e", "mcp_shop_change_price", "mcp_screen", "failed"),
  ];
  expect(screensOf(steps).map((s) => [s.id, s.earlier])).toEqual([
    ["a", true],
    ["b", false],
    ["d", false],
  ]);
  expect(screensOf([])).toEqual([]);
});
