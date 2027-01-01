// cspell:ignore Personnel perso
import { describe, expect, it } from "vitest";
import { spacesToShow } from "./spaceSwitch";
import { workspaceLabel, type WorkspaceLook } from "./workspaces";

const space = (id: string, name = id, own = false): WorkspaceLook => ({
  id,
  name,
  kind: own ? "personal" : "team",
  role: "member",
  default_name: own,
  icon: {},
});
const own = space("own", "Personal", true);
const all = [own, ...["Acme", "Books", "Choir", "Dance", "Errands", "Film"].map((n) => space(n))];
const label = (w: WorkspaceLook) => workspaceLabel(w, "Personnel");
const ids = (list: WorkspaceLook[]) => list.map((w) => w.id);

describe("the list of the spaces", () => {
  it("shows the first ones, and the one that is open wherever its name puts it", () => {
    const found = all.slice(0, 5);
    const show = (current: WorkspaceLook) => ids(spacesToShow({ found, all, current, typed: "", label }));
    expect(show(own)).toEqual(["own", "Acme", "Books", "Choir", "Dance"]);
    expect(show(all[6]!)).toEqual(["own", "Acme", "Books", "Choir", "Film"]);
  });

  it("waits with nothing, not with the open one alone", () => {
    expect(spacesToShow({ found: [], all, current: own, typed: "", label })).toEqual([]);
  });

  it("finds the personal one by the word the reader sees", () => {
    const show = (typed: string, found: WorkspaceLook[]) =>
      ids(spacesToShow({ found, all, current: own, typed, label }));
    expect(show("perso", [own])).toEqual(["own"]);
    expect(show("PERSONNEL", [])).toEqual(["own"]);
    expect(show("personal", [own])).toEqual([]);
    expect(show("ch", [all[3]!])).toEqual(["Choir"]);
  });
});
