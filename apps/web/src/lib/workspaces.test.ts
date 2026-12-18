import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { COLORS, SYMBOLS, canManage, colorOf, pickWorkspace, workspaceLabel } from "./workspaces";

const rust = readFileSync(join(__dirname, "../../../../crates/identity/src/workspace.rs"), "utf8");
const listed = (name: string) =>
  new RegExp(`pub const ${name}: \\[&str; \\d+\\] = \\[([^\\]]+)\\]`)
    .exec(rust)?.[1]
    ?.match(/"([^"]+)"/g)
    ?.map((s) => s.slice(1, -1));

const personal = { id: "p", kind: "personal", name: "Personal", default_name: true };
const home = { id: "h", kind: "family", name: "Home", default_name: false };

describe("workspaces", () => {
  it("offers the symbols and colours the server accepts", () => {
    expect(Object.keys(SYMBOLS)).toEqual(listed("SYMBOLS"));
    expect([...COLORS]).toEqual(listed("COLORS"));
  });

  it("names the personal workspace in the reader's language until it is renamed", () => {
    expect(workspaceLabel(personal, "Personnel")).toBe("Personnel");
    expect(workspaceLabel({ ...personal, name: "Mon coin", default_name: false }, "Personnel")).toBe(
      "Mon coin",
    );
    // A shared workspace always shows its own name, even one called "Personal".
    expect(workspaceLabel({ ...home, name: "Personal" }, "Personnel")).toBe("Personal");
  });

  it("opens the chosen workspace while it exists, else the personal one", () => {
    expect(pickWorkspace([home, personal], "h")).toBe(home);
    expect(pickWorkspace([home, personal], null)).toBe(personal);
    expect(pickWorkspace([home, personal], "gone")).toBe(personal);
    expect(pickWorkspace([home], null)).toBe(home);
    expect(pickWorkspace([], "h")).toBeUndefined();
  });

  it("lets owners and admins change a workspace, and colours it gray by default", () => {
    expect(["owner", "admin", "member", "viewer"].map((role) => canManage({ role }))).toEqual([
      true,
      true,
      false,
      false,
    ]);
    expect(colorOf({})).toBe("gray");
    expect(colorOf({ color: "violet" })).toBe("violet");
    expect(colorOf({ color: "#ff0000" })).toBe("gray");
  });
});
