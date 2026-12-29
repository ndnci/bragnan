import { describe, expect, it } from "vitest";
import document from "@bragnan/sdk/openapi.json";
import { isPrivate, mayKeep } from "./paths";

const ID = "01a2bf05-0000-7000-8000-000000000000";
const reads = Object.entries(document.paths as Record<string, object>)
  .filter(([, methods]) => "get" in methods)
  .map(([path]) => path);

describe("what a device may keep", () => {
  it("keeps requests, answers, tasks and what was told", () => {
    for (const path of [
      "me",
      "runs/board",
      `runs/${ID}`,
      `runs/${ID}/answer`,
      "tasks",
      "notifications",
      "files",
    ])
      expect(mayKeep(`/api/v1/${path}`), path).toBe(true);
  });

  it("never keeps what is secret, private or of the administration", () => {
    const never =
      /vault|bank|health|admin|token|passkey|totp|session|private|secret|card-issuers|issued|backups|share|key/;
    const kept = reads.filter((path) => mayKeep(path.replace(/\{[^}]+\}/g, ID)));
    expect(kept.length).toBeGreaterThan(15);
    expect(kept.filter((path) => never.test(path))).toEqual([]);
    expect(mayKeep(`/api/v1/files/${ID}/content`)).toBe(false);
  });

  it("names only addresses that exist", () => {
    const kept = reads.filter((path) => mayKeep(path.replace(/\{[^}]+\}/g, ID)));
    for (const path of ["/api/v1/runs/{id}/sources", "/api/v1/calendar/events", "/api/v1/setup/status"])
      expect(kept).toContain(path);
  });

  it("sees a private request in its answer", () => {
    expect(isPrivate({ id: ID, private: "blank" })).toBe(true);
    expect(isPrivate({ id: ID, private: null })).toBe(false);
    expect(isPrivate([{ id: ID }])).toBe(false);
  });
});
