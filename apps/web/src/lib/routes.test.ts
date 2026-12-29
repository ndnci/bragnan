import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import {
  afterSignIn,
  connectingOf,
  PAGES,
  PANELS,
  PATHS,
  pathOf,
  routeOf,
  routeOfPanel,
  signInPath,
} from "./routes";
import { settingsTabs } from "./settingsTabs";

const ID = "018f3a1e-7c2b-7a10-9c3e-5d1f0a2b3c4d";
const sample = (path: string) =>
  path
    .replace("{id}", ID)
    .replace("{helper}", ID)
    .replace("{view}", ID)
    .replace("{row}", ID)
    .replace("{app}", "org.example.weather")
    .replace("{word}", "everyday")
    .replace("{date}", "2026-12-19")
    .replace("{trail...}", "Photos/2026");

describe("the addresses of the app", () => {
  it("lead somewhere, and what is there has that one address", () => {
    for (const path of PATHS) {
      const route = routeOf(sample(path));
      expect(route, path).not.toBeNull();
      expect(pathOf(route!), path).toBe(sample(path));
    }
    expect(new Set(PATHS).size).toBe(PATHS.length);
  });

  it("include every panel and every section", () => {
    for (const panel of PANELS) expect(routeOf(pathOf(routeOfPanel(panel)))?.panel, panel).toBe(panel);
    for (const { id, panel } of settingsTabs)
      expect(routeOf(pathOf({ panel, section: id })), id).toEqual({ panel, section: id });
  });

  it("go on opening a view that moved to another section", () => {
    const route = routeOf("/account/general/layouts-phone");
    expect(route).toEqual({ panel: "account", section: "home", view: "layouts-phone" });
    expect(pathOf(route!)).toBe("/account/home/layouts-phone");
  });

  it("keep the list of tasks beside the view", () => {
    expect(routeOf(`/tasks/board?list=${ID}`)).toEqual({ panel: "tasks", view: "board", list: ID });
    expect(pathOf({ panel: "tasks", view: "board", list: "inbox" })).toBe("/tasks/board?list=inbox");
    expect(routeOf("/tasks?list=../x")).toEqual({ panel: "tasks" });
  });

  it("carry the folders of a drive, whatever their ids are", () => {
    const trail = ["/Photos/Été ~ 2026", "id%2F#?x"];
    const path = pathOf({ panel: "files", drive: ID, trail });
    expect(path).not.toContain("%2F");
    expect(routeOf(path)).toEqual({ panel: "files", drive: ID, trail });
  });

  it("are nothing else", () => {
    for (const bad of [
      "/nowhere",
      "/tasks/1",
      "/tasks/board/x",
      "/admin/general",
      "/account/members",
      "/admin/githubApp",
      "/apps/weather",
      `/tables/${ID}/rows/1`,
      `/tables/${ID}/views/board`,
      "/calendar/week/2026-13-01",
      "/files/drives/x",
      "//evil.example/tasks",
      "/\\evil.example",
      "https://evil.example/tasks",
      "tasks",
      "",
    ])
      expect(routeOf(bad), bad).toBeNull();
    expect(routeOf("/memory/people/")).toEqual({ panel: "memory", tab: "people" });
  });

  it("are the ones the server and the documentation are checked against", () => {
    const file = "../../contracts/app-routes.json";
    const sections = Object.fromEntries(
      settingsTabs.map(({ id, panel }) => [id, pathOf({ panel, section: id })]),
    );
    const now = { paths: [...PATHS, ...PAGES], sections };
    // `pnpm --filter @bragnan/web routes:write` after a change to the table.
    if (process.env.WRITE_ROUTES) writeFileSync(file, `${JSON.stringify(now, null, 2)}\n`);
    expect(existsSync(file)).toBe(true);
    expect(JSON.parse(readFileSync(file, "utf8"))).toEqual(now);
  });
});

describe("signing in", () => {
  it("comes back to the address asked for, and only to one of the app's", () => {
    expect(signInPath("/admin/domains")).toBe(`/login?next=${encodeURIComponent("/admin/domains")}`);
    expect(signInPath("/")).toBe("/login");
    expect(signInPath("//evil.example")).toBe("/login");
    expect(afterSignIn("/tasks?list=inbox")).toBe("/tasks?list=inbox");
    for (const bad of [null, "", "//evil.example", "https://evil.example/tasks", "javascript:alert(1)", "/x"])
      expect(afterSignIn(bad), String(bad)).toBe("/");
  });

  it("comes back to the computer that waits, with nothing but what the desktop app gives", () => {
    const challenge = "aB3-_".repeat(8) + "xyz";
    const address = `/connect?challenge=${challenge}&name=Ada%27s+laptop`;
    expect(connectingOf(address)).toEqual({ challenge, name: "Ada's laptop" });
    expect(connectingOf(afterSignIn(`${address}&other=1#x`))).toEqual({ challenge, name: "Ada's laptop" });
    expect(afterSignIn(`${address}&other=1`)).not.toContain("other");
    const long = `/connect?challenge=${challenge}&name=%E2%80%AEa%00b${"c".repeat(200)}`;
    expect(connectingOf(long)?.name).toBe(`ab${"c".repeat(78)}`);
    for (const bad of ["/connect", "/connect?challenge=short", `//connect?challenge=${challenge}`])
      expect(connectingOf(bad), bad).toBeNull();
    expect(afterSignIn("/connect")).toBe("/");
  });
});
