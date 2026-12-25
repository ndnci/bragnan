import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import type { InstanceSetting, InstanceSettingField } from "./api";
import {
  AMOUNTS,
  asLines,
  draftOf,
  fromLines,
  isAbout,
  isMissing,
  isOn,
  keepsSecret,
  OPTION_CARDS,
  SERVICES,
  valuesOf,
} from "./instanceOptions";

const root = join(__dirname, "../../../..");
const catalog = readFileSync(join(root, "crates/settings/src/catalog.rs"), "utf8");
const texts = JSON.parse(readFileSync(join(root, "packages/i18n/messages/en.json"), "utf8")).options;

const field = (name: string, kind: string, of: Partial<InstanceSettingField> = {}): InstanceSettingField => ({
  name,
  kind,
  set: false,
  required: false,
  choices: [],
  zero: false,
  ...of,
});
const google = (of: Partial<InstanceSetting> = {}): InstanceSetting => ({
  id: "google",
  source: "app",
  variables: [],
  sensitive: false,
  fields: [
    field("client_id", "text", { value: "one", required: true }),
    field("client_secret", "secret", { set: true, required: true }),
    field("drive_access", "choice", { value: "file", choices: ["file", "full"] }),
  ],
  ...of,
});

describe("settings of the server", () => {
  it("every one the server has is on a screen, with its texts", () => {
    // `service("google", …)`, `alone("trash", …)`, `feature("feature_openai_api", …)` and `id: "oidc"` in the catalog of the server.
    const units = [...catalog.matchAll(/(?:service|alone|feature)\(\s*"(\w+)"|\bid: "(\w+)"/g)].map(
      (m) => m[1] ?? m[2]!,
    );
    expect(units.length).toBeGreaterThan(20);
    const shown: string[] = Object.values(OPTION_CARDS).flat();
    expect([...shown].sort()).toEqual([...new Set(units)].sort());
    expect(Object.keys(texts.units).sort()).toEqual([...shown].sort());
    for (const id of shown) {
      expect(texts.units[id].name, id).toBeTruthy();
      expect(texts.units[id].about, id).toBeTruthy();
    }
    expect([...Object.keys(AMOUNTS), ...Object.keys(SERVICES)].filter((id) => !shown.includes(id))).toEqual(
      [],
    );
  });

  it("asks for a key only for a service that has one", () => {
    const search: InstanceSetting = {
      ...google(),
      id: "web_search",
      fields: [
        field("service", "choice", { value: "searxng", required: true, choices: ["searxng", "brave"] }),
        field("url", "url", { required: true, when: { field: "service", is: ["searxng"] } }),
        field("api_key", "secret", { required: true, when: { field: "service", is: ["brave"] } }),
      ],
    };
    const own = { service: "searxng", url: "http://search:8080", api_key: "left from before" };
    expect(search.fields.filter((f) => isAbout(f, own)).map((f) => f.name)).toEqual(["service", "url"]);
    expect(isMissing(search, { ...own, api_key: "" })).toBe(false);
    expect(valuesOf(search, own, new Set())).toEqual({ service: "searxng", url: "http://search:8080" });
    expect(isMissing(search, { service: "brave", url: "", api_key: "" })).toBe(true);
    expect(isMissing(search, { service: "brave", url: "", api_key: "k" })).toBe(false);
  });

  it("keeps a saved secret only for the client it was given for", () => {
    const s = google();
    const secret = s.fields[1]!;
    const draft = draftOf(s);
    expect(draft).toEqual({ client_id: "one", client_secret: "", drive_access: "file" });
    expect(keepsSecret(s, secret, draft)).toBe(true);
    expect(isMissing(s, draft)).toBe(false);
    expect(keepsSecret(s, secret, { ...draft, client_id: "two" })).toBe(false);
    expect(isMissing(s, { ...draft, client_id: "two" })).toBe(true);
    expect(isMissing(s, { ...draft, client_id: "two", client_secret: "new" })).toBe(false);
    expect(isMissing(s, { ...draft, client_id: " " })).toBe(true);
  });

  it("asks again for the key of a search service when the service changes", () => {
    const s: InstanceSetting = {
      id: "web_search",
      source: "app",
      variables: [],
      sensitive: false,
      fields: [
        field("service", "choice", { value: "brave", required: true, choices: ["off", "brave", "exa"] }),
        field("api_key", "secret", { set: true }),
      ],
    };
    const key = s.fields[1]!;
    const draft = draftOf(s);
    expect(keepsSecret(s, key, draft)).toBe(true);
    expect(keepsSecret(s, key, { ...draft, service: "exa" })).toBe(false);
  });

  it("sends a secret only when one was typed, or taken away", () => {
    const s = google();
    const draft = draftOf(s);
    expect(valuesOf(s, draft, new Set())).toEqual({ client_id: "one", drive_access: "file" });
    expect(valuesOf(s, draft, new Set(["client_secret"]))).toMatchObject({ client_secret: "" });
    expect(valuesOf(s, { ...draft, client_secret: "new" }, new Set(["client_secret"]))).toMatchObject({
      client_secret: "new",
    });
  });

  it("writes a list one entry per line", () => {
    expect(asLines("http://a.lan:1, http://b.lan:2,")).toBe("http://a.lan:1\nhttp://b.lan:2");
    expect(fromLines(" http://a.lan:1\n\nhttp://b.lan:2 ")).toBe("http://a.lan:1,http://b.lan:2");
    expect(asLines(undefined)).toBe("");
  });

  it("a service that is saved as off is not set up", () => {
    expect(isOn(google())).toBe(true);
    expect(isOn(google({ source: "default" }))).toBe(false);
    const push = (value: string) =>
      google({ id: "mobile_push", fields: [field("service", "choice", { value })] });
    expect(isOn(push("expo"))).toBe(true);
    expect(isOn(push("off"))).toBe(false);
    const webhooks = (value: string) =>
      google({ id: "webhooks", fields: [field("enabled", "toggle", { value })] });
    expect(isOn(webhooks("true"))).toBe(true);
    expect(isOn(webhooks("false"))).toBe(false);
    const papers = google({
      id: "papers",
      source: "default",
      fields: [field("service", "choice", { default: "on", choices: ["on", "off"] })],
    });
    expect(isOn(papers)).toBe(true);
    const search = google({
      id: "web_search",
      source: "default",
      fields: [field("service", "choice", { default: "off", choices: ["off", "brave"] })],
    });
    expect(isOn(search)).toBe(false);
  });
});
