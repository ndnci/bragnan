import { expect, it } from "vitest";
import { inBar, toggled, workspaceRow } from "./shortcuts";

it("adds a row to the bar, then takes it away", () => {
  expect(toggled([], "files")).toEqual(["files"]);
  expect(toggled(["files", "theme"], "files")).toEqual(["theme"]);
});

it("keeps the order of the menu, and leaves out what cannot be opened any more", () => {
  const rows = [workspaceRow("a"), "files", "tasks", "theme"].map((id) => ({ id }));
  const chosen = ["theme", workspaceRow("gone"), "files", workspaceRow("a")];
  expect(inBar(rows, chosen).map((r) => r.id)).toEqual(["workspace:a", "files", "theme"]);
});
